// While a task uses this tab: a ring round the page and a card in its lower right corner naming the task and its last
// step, with Take over (the tab is the user's until they hand it back) and Stop (the task stops using this browser).
// Look only: a teal ring, an eye, no Take over (there's nothing to take). While the user has the tab, the card stays,
// with Hand back. The card shrinks to a chip when the pointer comes near it, so the page under it stays usable, and
// opens again under the pointer. Hidden while a screenshot is taken; the ring and card stay out of recordings.

(() => {
  if (globalThis.__zeroIndicator) return;
  globalThis.__zeroIndicator = true;
  let host = null,
    shadow = null,
    hiddenForShot = false,
    name = null,
    look = false,
    held = false,
    step = "",
    refused = "",
    stoppedFor = null;

  const svg = (paths) =>
    `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths}</svg>`;
  // Zero's mark, and Lucide's eye and hand (ISC): icons.js's.
  const MARK = svg(
    '<path d="M12 2.5 20.5 7.3v9.4L12 21.5 3.5 16.7V7.3Z"/><path d="M12 12V2.5M12 12 3.5 16.7M12 12l8.5 4.7"/>'
  );
  const EYE = svg(
    '<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/>'
  );
  const HAND = svg(
    '<path d="M18 11V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2"/><path d="M14 10V4a2 2 0 0 0-2-2a2 2 0 0 0-2 2v2"/><path d="M10 10.5V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2v8"/><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"/>'
  );
  const STOP =
    '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="5" width="14" height="14" rx="2.5" fill="currentColor"/></svg>';

  function build() {
    host = document.createElement("zero-indicator");
    host.style.cssText =
      "all: initial; position: fixed; inset: 0; pointer-events: none; z-index: 2147483647;";
    shadow = host.attachShadow({ mode: "closed" });
    // Zero's tokens (the console's styles.css), light and dark by the system's setting.
    shadow.innerHTML = `
      <style>
        :host { --menu: rgb(255 255 255); --stroke: rgb(228 228 228); --ink: oklch(0.2 0 0); --muted: oklch(0.5 0 0);
                --chip: rgb(237 237 237); --hover: rgb(226 226 226); --knob: oklch(0.2 0 0); --on-knob: #fff;
                --orange: rgb(255 141 40); --teal: rgb(0 195 208); --teal-text: rgb(5 112 120); --red: rgb(194 0 28);
                --red-wash: rgb(255 56 60 / 0.1); --red-hover: rgb(255 56 60 / 0.16);
                --shadow: 0 0 0 1px var(--stroke), 0 10px 30px -8px rgb(0 0 0 / 0.25); }
        @media (prefers-color-scheme: dark) {
          :host { --menu: rgb(33 33 34); --stroke: rgb(51 52 54); --ink: oklch(0.94 0 0); --muted: oklch(0.7 0 0);
                  --chip: rgb(56 56 56); --hover: rgb(70 70 72); --knob: oklch(0.94 0 0); --on-knob: oklch(0.2 0 0);
                  --orange: rgb(255 146 48); --teal: rgb(0 210 224); --teal-text: rgb(0 210 224); --red: rgb(255 112 105);
                  --red-wash: rgb(255 66 69 / 0.14); --red-hover: rgb(255 66 69 / 0.22);
                  --shadow: 0 0 0 1px var(--stroke), 0 10px 30px -8px rgb(0 0 0 / 0.6); }
        }
        .ring { position: fixed; inset: 0; box-shadow: inset 0 0 0 2px var(--orange); pointer-events: none; }
        .ring.look { box-shadow: inset 0 0 0 2px var(--teal); }
        .card { position: fixed; right: 14px; bottom: 14px; box-sizing: border-box; width: 272px; max-width: calc(100vw - 28px);
                padding: 10px 10px 8px 12px; border-radius: 14px; background: var(--menu); color: var(--ink);
                box-shadow: var(--shadow); pointer-events: auto; font: 450 12.5px/1.4 -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
                -webkit-font-smoothing: antialiased; }
        .card.aside, .card.aside * { pointer-events: none; }
        .c1 { display: flex; align-items: center; gap: 8px; font-weight: 600; font-size: 13px; }
        .mk { flex: none; display: flex; width: 15px; height: 15px; color: var(--orange); }
        .look .mk { color: var(--teal); }
        .held .mk { color: var(--ink); }
        .mk svg { width: 100%; height: 100%; }
        .name { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
        .pill { flex: none; height: 20px; padding: 0 7px; border-radius: 999px; display: none; align-items: center; font-size: 11.5px; font-weight: 550;
                color: var(--teal-text); background: color-mix(in oklch, var(--teal) 13%, transparent); }
        .look .pill { display: inline-flex; }
        .step { margin: 3px 0 0 23px; height: 17px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
        .step.bad { color: var(--red); }
        .acts { display: flex; gap: 4px; margin: 8px 0 0 17px; }
        button { all: unset; box-sizing: border-box; display: inline-flex; align-items: center; gap: 5px; height: 26px; padding: 0 9px; border-radius: 8px;
                 font-size: 12.5px; font-weight: 550; cursor: pointer; white-space: nowrap; transition: background-color 150ms, filter 150ms; }
        button:focus-visible { outline: 2px solid var(--ink); outline-offset: 1px; }
        button[hidden] { display: none; }
        .take { background: var(--chip); color: var(--ink); }
        .take:hover { background: var(--hover); }
        .take.primary { background: var(--knob); color: var(--on-knob); }
        .take.primary:hover { background: var(--knob); }
        .take.primary:active { filter: brightness(0.9); }
        .stop { background: var(--red-wash); color: var(--red); }
        .stop:hover { background: var(--red-hover); }
        .stop svg { width: 11px; height: 11px; }
        /* The chip: the mark and the name, near the pointer. */
        .card.mini { width: auto; max-width: 240px; height: 34px; padding: 0 12px 0 10px; border-radius: 17px; display: flex; align-items: center; }
        .card.mini .step, .card.mini .acts, .card.mini .pill { display: none; }
        .card.mini .c1 { font-size: 12.5px; font-weight: 550; }
        .card.stopped .acts { display: none; }
        .card.stopped .step { white-space: normal; height: auto; }
        .card.stopped .mk { color: var(--red); }
      </style>
      <div class="ring"></div>
      <div class="card" role="status">
        <div class="c1"><span class="mk"></span><span class="name"></span><span class="pill">Look only</span></div>
        <div class="step"></div>
        <div class="acts"><button class="take" type="button"></button><button class="stop" type="button">${STOP}Stop</button></div>
      </div>`;
    shadow.querySelector(".take").addEventListener("click", () => {
      chrome.runtime.sendMessage({
        type: held ? "zero-handback" : "zero-take",
      });
    });
    shadow.querySelector(".stop").addEventListener("click", () => {
      chrome.runtime.sendMessage({ type: "zero-stop" });
      stoppedFor = name;
      show(null);
      setTimeout(() => {
        stoppedFor = null;
        show(name);
      }, 4000);
    });
  }

  const $ = (selector) => shadow.querySelector(selector);

  function show(task) {
    name = task;
    if (!name && !held && !stoppedFor) {
      host?.remove();
      watch(false);
      return;
    }
    if (!host) build();
    const card = $(".card");
    card.classList.toggle("look", look && !held && !stoppedFor);
    card.classList.toggle("held", held);
    card.classList.toggle("stopped", !!stoppedFor && !held);
    $(".ring").classList.toggle("look", look);
    $(".mk").innerHTML =
      stoppedFor && !held ? STOP : held ? HAND : look ? EYE : MARK;
    const line = $(".step");
    line.classList.toggle("bad", !!refused && !held && !stoppedFor);
    if (held) {
      $(".name").textContent = "You have this tab";
      line.textContent = name
        ? `${name} waits for it`
        : "Hand it back when you're done";
    } else if (stoppedFor) {
      $(".name").textContent = "Stopped";
      line.textContent = `${stoppedFor} won't use this Chrome until you write to it.`;
    } else {
      $(".name").textContent = name;
      line.textContent = refused || step || (look ? "Reading" : "Working");
    }
    const take = $(".take");
    take.textContent = held ? "Hand back" : "Take over";
    take.className = held ? "take primary" : "take";
    take.hidden = look && !held;
    $(".stop").hidden = held;
    $(".ring").style.display = recording || held || stoppedFor ? "none" : "";
    card.style.display = recording ? "none" : "";
    host.style.display = hiddenForShot ? "none" : "block";
    if (!host.isConnected) document.documentElement.appendChild(host);
    watch(!recording);
  }

  let recording = false;

  // Near the card, the pointer shrinks it to a chip; on the chip (or the card), it opens.
  let watching = false;
  function near(event) {
    const card = shadow?.querySelector(".card");
    if (!card || card.style.display === "none") return;
    const box = card.getBoundingClientRect();
    const on =
      event.clientX >= box.left &&
      event.clientX <= box.right &&
      event.clientY >= box.top &&
      event.clientY <= box.bottom;
    const close =
      event.clientX >= box.left - 48 &&
      event.clientY >= box.top - 48 &&
      event.clientX <= box.right + 48 &&
      event.clientY <= box.bottom + 48;
    card.classList.toggle("mini", close && !on);
  }
  function watch(on) {
    if (on === watching) return;
    watching = on;
    if (on)
      addEventListener("pointermove", near, { capture: true, passive: true });
    else removeEventListener("pointermove", near, { capture: true });
  }

  let aside = null;
  function standAside() {
    const card = shadow?.querySelector(".card");
    if (!card) return;
    card.classList.add("aside");
    clearTimeout(aside);
    aside = setTimeout(() => card.classList.remove("aside"), 1000);
  }

  /** The ring and card while nothing else hides them; a ripple or a pointer on a page no task drives shows neither. */
  function parts() {
    for (const part of shadow.querySelectorAll(".ring, .card"))
      part.style.display = recording || !name ? "none" : "";
  }

  // Where a click landed: a ring that grows and fades, for the user and for a recording.
  function ripple(x, y) {
    if (!host) build();
    if (!host.isConnected) document.documentElement.appendChild(host);
    host.style.display = "block";
    parts();
    const ring = document.createElement("div");
    ring.style.cssText = `position: fixed; left: ${x - 14}px; top: ${y - 14}px; width: 28px; height: 28px; border-radius: 50%;
      border: 2px solid var(--orange); background: color-mix(in oklch, var(--orange) 18%, transparent); pointer-events: none;
      transition: transform .45s ease-out, opacity .45s ease-out;`;
    shadow.appendChild(ring);
    requestAnimationFrame(() => {
      ring.style.transform = "scale(1.8)";
      ring.style.opacity = "0";
    });
    setTimeout(() => ring.remove(), 600);
  }

  // While recording: a pointer that glides to where the agent acts, so the video reads as someone using the page.
  let cursor = null;
  function glide(x, y) {
    if (!host) build();
    if (!host.isConnected) document.documentElement.appendChild(host);
    host.style.display = "block";
    parts();
    if (!cursor) {
      cursor = document.createElement("div");
      cursor.innerHTML = `<svg width="22" height="26" viewBox="0 0 22 26"><path d="M2 2 L2 21 L7.2 16.6 L10.6 24 L14 22.4 L10.7 15.2 L17.6 15.2 Z" fill="#111" stroke="#fff" stroke-width="1.6" stroke-linejoin="round"/></svg>`;
      cursor.style.cssText = `position: fixed; left: 0; top: 0; width: 22px; height: 26px; pointer-events: none; filter: drop-shadow(0 1px 2px rgba(0,0,0,.35));
        transform: translate(${innerWidth / 2}px, ${innerHeight / 2}px); transition: transform .38s cubic-bezier(.3, .7, .25, 1);`;
      shadow.appendChild(cursor);
      cursor.getBoundingClientRect();
    }
    cursor.style.transform = `translate(${x - 2}px, ${y - 2}px)`;
  }

  chrome.runtime.onMessage.addListener((message, _, answer) => {
    if (message.type === "zero-cursor") glide(message.x, message.y);
    if (message.type === "zero-recording" && !message.on && cursor) {
      cursor.remove();
      cursor = null;
    }
    // The card stands aside for an agent's click, so the click lands on the page under it.
    if (message.type === "zero-click") {
      ripple(message.x, message.y);
      standAside();
      answer(true);
    }
    // While recording, the ring and card stay out of the video; the clicks' ripples stay in.
    if (message.type === "zero-recording") {
      recording = message.on;
      if (shadow) show(name);
    }
    if (message.type === "zero-held") {
      held = message.on;
      show(name);
    }
    // The task's last step here, or what was refused: the refusal until the next step.
    if (message.type === "zero-step") {
      if (message.step) [step, refused] = [message.step, ""];
      if (message.refused) refused = message.refused;
      if (name) show(name);
    }
    if (message.type === "zero-driving") {
      if (typeof message.recording === "boolean") recording = message.recording;
      if (typeof message.look === "boolean") look = message.look;
      show(message.name);
    }
    if (message.type === "zero-hide") {
      hiddenForShot = message.hidden;
      if (host) host.style.display = hiddenForShot ? "none" : "block";
      // A frame for the change to be drawn before the screenshot.
      requestAnimationFrame(() => requestAnimationFrame(() => answer(true)));
      return true;
    }
  });
})();
