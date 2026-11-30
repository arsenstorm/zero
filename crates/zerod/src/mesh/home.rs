//! This machine's node as zerod opens it at start: its two keys (signing, and an X25519 key of the mesh's own, not the
//! tunnel's) and its folder's record (node.rs's `Record`) in a vault item of their own (vault.rs's `MESH`; a file
//! beside the home for a zerod that isn't the user's), its folder `mesh` in the home. The keys are kept before the
//! network is made, so a crash between the two makes it with them on the next start (`Node::start`). A node that
//! doesn't open stays shut, and says why: never a new network over it. Switched off (`mesh.node`), nothing is opened
//! or made.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::node::{Node, Record};
use super::pair::Codes;
use super::{Identity, Machine};
use crate::vault::Vault;

/// What the item holds before the record: the signing key, then the X25519 key.
const KEYS: usize = 64;

#[derive(Default)]
pub struct Mesh {
    on: bool,
    /// Links to the other members (`mesh.links`): off, a member's dial is answered as the tunnel's, as before.
    links: bool,
    identity: Option<Identity>,
    node: Option<Arc<Mutex<Node>>>,
    error: Option<String>,
    /// Add machine's codes on offer, and the pairings waiting on this machine's user (server/machines.rs).
    pub codes: Mutex<Codes>,
    pub pairings: Mutex<HashMap<String, Pairing>>,
}

/// A pairing waiting on this machine's user: the check code, the other machine, where the user's word goes, and
/// where the pairing's end comes (for whoever gave the word).
pub struct Pairing {
    pub check: String,
    pub them: super::Identity,
    pub decide: Option<tokio::sync::oneshot::Sender<bool>>,
    pub ended: Option<tokio::sync::oneshot::Receiver<Result<(), String>>>,
}

/// The record, in the item after the keys: written with them each time. Read once, at start, as the node reads it
/// only as it opens (a second read that failed would be no record: a network made over a folder that isn't there).
struct Item {
    vault: Vault,
    keys: [u8; KEYS],
    record: Option<Vec<u8>>,
}

impl Record for Item {
    fn read(&self) -> Option<Vec<u8>> {
        self.record.clone()
    }

    fn write(&mut self, record: &[u8]) -> std::io::Result<()> {
        self.vault.write(&[&self.keys[..], record].concat()).map_err(std::io::Error::other)
    }
}

impl Mesh {
    pub fn start(home: &Path, vault: Vault) -> Mesh {
        let settings = crate::server::Settings::load(home);
        let (on, links) = (settings.mesh_on("node"), settings.mesh_on("links"));
        // Off unless set, as phones join the network only once the user's check passes (phase8.md).
        let phones = settings.mesh.as_ref().and_then(|m| m.get("phones").copied()) == Some(true);
        if !on {
            return Mesh::default();
        }
        let folder = home.join("mesh");
        let kept = match vault.read() {
            Ok(Some(kept)) if kept.len() < KEYS => Err("the mesh's keys, cut short".to_string()),
            Ok(Some(kept)) => Ok(kept),
            Ok(None) if folder.join("log").exists() => Err("a mesh folder with no keys for it".to_string()),
            Ok(None) => {
                let keys: [u8; KEYS] = crate::noise::random();
                vault.write(&keys).map(|()| keys.to_vec())
            }
            Err(error) => Err(error),
        };
        let kept = match kept {
            Ok(kept) => kept,
            Err(error) => return Mesh::shut(None, error),
        };
        let (keys, record) = kept.split_at(KEYS);
        let (keys, record): ([u8; KEYS], _) = (keys.try_into().expect("64"), (!record.is_empty()).then(|| record.to_vec()));
        let machine = Machine::from_bytes(keys[..32].try_into().expect("32"), keys[32..].try_into().expect("32"));
        let identity = machine.public();
        match Node::start(&folder, machine, Box::new(Item { vault, keys, record })) {
            Ok(mut node) => {
                node.set_phones(phones);
                Mesh { on, links, identity: Some(identity), node: Some(Arc::new(Mutex::new(node))), ..Mesh::default() }
            }
            Err(error) => Mesh::shut(Some(identity), error),
        }
    }

    /// A mesh of a node opened already (a test's; a network joined, in time).
    pub fn with(node: Node) -> Mesh {
        Mesh { on: true, links: true, identity: Some(node.identity()), node: Some(Arc::new(Mutex::new(node))), ..Mesh::default() }
    }

    /// With its links on or off.
    pub fn links(self, links: bool) -> Mesh {
        Mesh { links, ..self }
    }

    /// With `mesh.phones` on or off.
    pub fn phones(self, on: bool) -> Mesh {
        if let Some(node) = &self.node {
            node.lock().unwrap().set_phones(on)
        }
        self
    }

    /// Its node, while its links are on.
    pub fn linking(&self) -> Option<Arc<Mutex<Node>>> {
        self.node.clone().filter(|_| self.links)
    }

    fn shut(identity: Option<Identity>, error: String) -> Mesh {
        eprintln!("zerod: the mesh didn't open: {error}");
        Mesh { on: true, identity, error: Some(error), ..Mesh::default() }
    }

    /// Its node saves nothing more: before the home goes to the next zerod (main.rs).
    pub fn stop(&self) {
        if let Some(node) = &self.node {
            node.lock().unwrap_or_else(|e| e.into_inner()).stop()
        }
    }

    pub fn node(&self) -> Option<Arc<Mutex<Node>>> {
        self.node.clone()
    }

    /// What the `mesh` op says: public keys only.
    pub fn status(&self) -> Value {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let node = self.node.as_ref().map(|node| node.lock().unwrap_or_else(|e| e.into_inner()));
        json!({
            "on": self.on,
            "identity": self.identity.map(|i| json!({"signing": hex(&i.signing), "noise": hex(&i.noise)})),
            "network": node.as_ref().map(|node| hex(&node.log.root())),
            "members": node.as_ref().map(|node| node.log.members().iter().map(|m| hex(&m.signing)).collect::<Vec<_>>()),
            "phones": node.as_ref().map(|node| match node.phones_on() {
                Ok(()) => json!({"on": true}),
                Err(why) => json!({"on": false, "why": why}),
            }),
            "error": self.error,
        })
    }
}
