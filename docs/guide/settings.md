---
title: "Settings"
description: "Every setting in Zero: what it does, where it is and what it's set to by default."
order: 10
---

Settings is part of Zero's window. Its left column lists the pages. **General**, **Agents**, **Workspaces**, **Inbox and control bar** and **Devices** come first. Then two groups follow. **Tools** has Accounts and models, Browsers, Desktop and MCP servers. **Connections** has GitHub, Linear and Slack.

## Open Settings

- Press <kbd>⌘</kbd> <kbd>,</kbd>.
- Click the gear at the foot of the window's left rail.
- Click Zero's icon in the menu bar and choose **Settings…**.
- Right-click the control bar and choose **Settings…**.

Settings opens on **General**. When Zero's own checks find a problem, the gear has an orange dot, and Settings opens on General: the problem is in its **Health** section, near the foot. Each change takes effect at once, so the pages have no Save button.

## General

While Zero's plugin or an account is missing, the page starts with **Set up Zero**, a list of what's left to do:

| Step | Button | What it does |
|---|---|---|
| Zero plugin in your agents | **Install** | Installs the plugin, so agents ask you in Zero instead of waiting in a terminal. |
| An account for an agent | **Add account** | Opens **Accounts and models**. |
| Your phone (optional) | **Pair** | Opens **Devices**. |
| Chrome for agents (optional) | **Set up** | Opens **Browsers**. |

A step you've done shows **Done**. The list goes away once the plugin and an account are there.

| Setting | Where | What it does |
|---|---|---|
| Launch Zero at login | Settings › General › Zero | Opens Zero when you log in to your Mac, so agents can always reach you. |
| Start Zero's daemon at login | Settings › General › Zero | Shown only when the daemon doesn't start at login. Then it starts when Zero opens, not at login, and not without the app. When it's off in the Mac's Login Items, **Login Items** opens the Mac's settings, where you switch Zero back on. When Zero can't add it to Login Items, the row says why: **Move Zero to Applications to start it at login**, or **Not in a dev build**. |
| Needs you | Settings › General › Notifications | A notification when a task asks you something or has a step for you (**Over to you**), or one of its workers asks. Asks from agents outside Zero count too. On by default. |
| In trouble | Settings › General › Notifications | A notification when a task fails, gets stuck, runs out of usage, or is blocked. On by default. |
| Finished | Settings › General › Notifications | A notification when a task is done, replied, or waiting on someone else. On by default. |

Each kind of notification has a switch and a sound chip. The chip lists the Mac's alert sounds and **None**. You hear a sound as you pick it. The list marks the default with **(default)**: Blow for Needs you, Bottle for In trouble, Hero for Finished.

At the foot of General, **About**, **Health** and **Help**:

| Setting | Where | What it does |
|---|---|---|
| Zero and its version | Settings › General › About | Shows the version you have and whether it's up to date. **Check for updates** looks for an update. When an update is out, the row reads **Zero**, the new version's number and **is available**. Click **Update and restart** to install it. Zero quits and opens again as the new version. Running agents pause for a few seconds, then continue. Zero never updates without your click. |
| Icons | Settings › General › About | Which icons this copy of Zero draws. **Icons: Nucleo** in official builds. **Icons: Lucide** in a build from source, which differs in nothing else. |
| Health | Settings › General › Health | Zero's own checks: **zerod**, **The zero command**, **Quarantine**, **Open files**, **zerod's build**, **Crashes** and **Zero's window**. A check that isn't OK has its state as a pill: **Past** for a crash or hang that isn't recent, **Warning**, **Failing** or **Unknown**. A check that found a problem has its fix after the pill: **Restart zerod**, **Start zerod**, **Open report** or **Dismiss**. **Check now** runs the checks again. |
| Log | Settings › General › Help | **Show** opens the file where Zero records what it did and when. The row shows its path. |
| Show welcome again | Settings › General › Help | **Open** shows the welcome screens again. |

To give each task state its own sound, choose **Each state's sound…**. The dialog has a sound for **Needs you**, **Over to you**, **In trouble**, **Blocked**, **Replied**, **Waiting** and **Done**. Defaults: Blow for Needs you and Over to you, Bottle for In trouble and Blocked, Hero for the rest. When the states of one kind have different sounds, its chip reads **Each state's sound…**.

While you're in Zero, you hear the sound and get no notification. **None** turns the sound off for that kind.

[Tasks and workers](/docs/tasks-and-workers) explains the task states.

## Inbox and control bar

| Setting | Where | What it does |
|---|---|---|
| Inbox hotkey | Settings › Inbox and control bar › Inbox | The keys that open the inbox, from any app. Click the button, then press a combination that includes <kbd>⌘</kbd>, <kbd>⌥</kbd>, <kbd>⌃</kbd> or <kbd>⇧</kbd>. <kbd>Esc</kbd> cancels. Default: <kbd>⌥</kbd> <kbd>Space</kbd>. |
| Undo an answer | Settings › Inbox and control bar › Inbox | How long you can press <kbd>Esc</kbd> to take an answer back after you give it: **Off**, **1 s**, **2 s**, **3 s** or **5 s**. Default: **2 s**. |
| Unanswered asks expire after | Settings › Inbox and control bar › Inbox | How long an ask waits before it expires, unless the agent sets its own time: **15 min**, **1 h**, **4 h**, **1 day** or **Never**. Default: **1 h**. |
| Show the control bar | Settings › Inbox and control bar › Control bar | Off: asks reach you in Zero's window, in notifications and on the Dock instead. While it's off, the bar's other settings are greyed out and read **The control bar is off** on hover. On by default. |
| Inbox button | Settings › Inbox and control bar › Control bar | The bar's inbox, at its top: open asks, blue while one waits. On by default. |
| Dots | Settings › Inbox and control bar › Control bar | A dot for each task: **All tasks**, **Only those that need you**, **Pinned tasks only** or **None**. |
| Show agents from | Settings › Inbox and control bar › Control bar | **All workspaces** or **The window's workspace**. Other workspaces' agents show under their mark, folded while nothing there needs you. |
| Settings button | Settings › Inbox and control bar › Control bar | A button at the foot of the bar that opens this page. It comes out when the pointer is on the bar. Off by default. |
| Follow the active screen | Settings › Inbox and control bar › Placement | On: the bar moves to the screen you're using. Off by default. |
| Show the bar in Zero's window | Settings › Inbox and control bar › Placement | Puts the bar inside Zero's window instead of on the screen's edge: **When it fills the screen**, **Always** or **Never**. Default: **When it fills the screen**. |
| Agents in the bar | Settings › Inbox and control bar › Agents in the bar | What the bar shows, in its order and states: your tasks as the sidebar lists them, then agents outside Zero. Each row's **⋯** menu has **Pin to bar** or **Unpin from bar**, and a pinned row shows a pin after its name. An agent outside Zero's also has **Rename…** and **Remove…**, which asks again in its row: **Remove**, or **Remove and stop** when Zero can stop the agent. A removed agent comes back the next time it asks you something. Drag a row to change the order: a task moves in the sidebar's order too. **None yet** while the bar has nothing to show. |

A time you set in an earlier version of Zero stays in the list of choices.

See [The control bar](/docs/control-bar) for the bar, and [The inbox and asks](/docs/inbox-and-asks) for answering asks.

## Devices

| Setting | Where | What it does |
|---|---|---|
| Relay server | Settings › Devices › Relay | The relay that passes messages between your devices and this Mac. The messages are encrypted end to end, and the relay can't read them. Default: **Zero's relay**. To use your own, choose **Your own relay…**, type its `wss://` address and click **Use it**. **Change address…** changes it later. Phones paired before must pair again. The row shows the status under its name: **Not connected** (or **Not connected: no relay set**), **Connecting…**, **Connected: your devices can reach this Mac, with Zero open or not**, **Can't reach it:** and the reason, or **It has closed:** and the relay's message. When the day's 2 GB through the relay are used, it says so. |
| Add device… | Settings › Devices › Paired | Opens the steps to pair a phone and shows a QR code to scan with Zero on your phone. The code lasts five minutes. **New code** makes another. **Copy link** copies the same code as a link. |
| Each paired device | Settings › Devices › Paired | The device's name, when it was paired, and what it can do on this Mac. A device at **Work** reads and runs tasks, and approves commands that run as you on this Mac, outside a task's limits. A browser at **Work** is you in full on this Mac, whether you paired it or it joined with your account's sign-in and Secret Key. Its **⋯** menu has **Remove…**, which asks again in its row: **Remove** unpairs it, **Cancel** keeps it. **None yet** until you pair one. |
| Other Macs | Settings › Devices › Other Macs | **Enter a code…** joins another Mac. **None yet** until you join one. **Tasks from** picks whose tasks this window shows: **This Mac** or a joined Mac. A joined Mac's **⋯** menu has **Leave…**, which asks again in its row: **Leave** leaves it, **Cancel** keeps it. |

### Zero over Tailscale

If your devices are on one [Tailscale](https://tailscale.com) network (a tailnet), a browser on that tailnet can open Zero at this Mac's tailnet address. No relay is in the path.

Before you start, make sure that:

- Tailscale runs on this Mac and you are signed in.
- MagicDNS and HTTPS Certificates are on for your tailnet. Turn them on in Tailscale's admin console, on the **DNS** page.
- Nothing else on this Mac uses `tailscale serve` on port 443. Zero does not replace it.

To turn it on:

1. Go to Settings › Devices › Tailscale and click **Use Tailscale**. Zero runs `tailscale serve --bg --https=443` for its page on this Mac.
2. Click **New code**. Zero shows the address, such as `https://your-mac.your-tailnet.ts.net`, and a six-digit code. The code works once, for 10 minutes.
3. On the other device, open that address and type the code.

A browser on the tailnet is not let in because of its address. It must pair with a code, and it then proves its own key each time it connects. **Stop** removes Zero's page from `tailscale serve`. Browsers paired this way stay paired. Remove them in **Paired** if you want.

The Zero account is not available on the tailnet address: sign-in, passkeys and joining with your Secret Key work only at console.withzero.dev.

The iPhone app, coming soon, calls this Mac **Your Mac** and unpairs with **Unpair this phone**. See [The iPhone app](/docs/iphone).

## Agents

| Setting | Where | What it does |
|---|---|---|
| Zero plugin | Settings › Agents › Setup | Lets your agents reach your inbox and use your scratchpads. On: Zero installs its plugin in Claude Code and adds its MCP server to Codex and OpenCode. Off: it takes them out again. When something goes wrong, the reason shows under the row. |
| Archive done tasks | Settings › Agents › Tasks | When Zero archives a done task: **Once you've read it**, **After an hour**, **After a day**, **After a week** or **Never**. Default: **After a day**. An archived task comes back when something it follows changes. |
| Terminal app | Settings › Agents › Tasks | The app a task opens in, and where **Terminal** on a running command follows its output: Ghostty, Terminal, iTerm or Warp when installed, each with its icon, or **Other app…**. The task's actions name the app you chose, such as **Open in Ghostty**. By default, Ghostty when it's installed, else Terminal. |
| Suggest files after @ | Settings › Agents › Tasks | Typing <kbd>@</kbd> in a message box also lists files from the task's project, after your loops. Off by default. |
| Sending to a paused task | Settings › Agents › Tasks | What sending a message to a paused task does: **Ask**, **Resume and send** or **Queue message**. Default: **Ask**. Ticking **Don't ask again** in the dialog sets it too. |
| Plain answers | Settings › Agents › Tasks | Agents write their replies in short sentences and plain words, with steps as lists. A workspace can turn it off, under its own **Plain answers**. While this is off, every workspace's switch is off and can't be changed. The change takes effect the next time each task starts. On by default. |
| When a command looks stuck | Settings › Agents › Stuck commands | What Zero does about a command that looks stuck: **Tell me**, **Stop it** or **Never check**. A command looks stuck when it runs well past its usual time with no output and no CPU, or waits for input that no one will type. When Zero stops one, it tells the agent why, and the agent carries on. |
| Thresholds | Settings › Agents › Stuck commands | When a command counts as stuck, in one line, such as **3 min silent, or 3× its usual time.** **Change…** opens a dialog: **Hung after** (no output and no CPU for 1 to 15 minutes), **Past its usual time** (2× to 10× its usual time, and at least 1 to 30 minutes), and **Never stop commands containing**, words separated by commas, such as `migrate, deploy`. Hidden when the setting above is **Never check**. |

**Advanced** holds the settings that few people change. Click **Show** in its heading to see them, and **Hide** to fold them away again.

| Setting | Where | What it does |
|---|---|---|
| Let agents use their own subagents | Settings › Agents › Advanced | Off, the default: agents hand work to Zero workers, which you can see, steer and stop in Zero. On: Claude Code and Codex can also use their own subagents, which you can't see. The change takes effect the next time each task starts. |
| Summarise conversations at | Settings › Agents › Advanced | The size at which agents summarise their conversation: **CLI's default** (each CLI's own size), **200k**, **400k**, **600k**, **800k**, or **Other** for a number of tokens you type, such as `350k`. Each turn sends the whole conversation again, so on a model with a 1M-token context, summarising earlier makes long tasks use much less. The cost is that some detail is lost at each summary. Applies to Claude Code and Codex. OpenCode keeps its own size. The change takes effect the next time each task starts. |
| Shared build cache | Settings › Agents › Advanced | Agents' copies of a project reuse each other's compiled dependencies. Zero passes the tools to agents but never installs them. When this Mac lacks one, a pill such as **Needs sccache** shows beside the switch. Point at the pill for the `brew install` command. Off by default. |
| Task places command | Settings › Agents › Advanced | A command that tells Zero which folder each ticket's task runs in. Empty by default. See below. |

The task places command must print JSON: a list of tickets and their places, such as `[{"ticket": "…", "place": "…"}]`. Zero runs it in your login shell every five minutes. A task filed under one of those tickets shows that place as its **Where**, instead of its folder. Zero saves the command when you press <kbd>Return</kbd> or leave the field.

See [Tasks and workers](/docs/tasks-and-workers) for workers and archiving.

### Git

The **Git** section of the Agents page. Its settings change who agents commit as: only the agents' Git, not your own terminal's.

| Setting | Where | What it does |
|---|---|---|
| Agents commit as their own account | Settings › Agents › Git | On: the account below commits and signs the agents' commits, so they show as verified. Your terminal keeps your own key. Off by default. While it's off, the rows below are hidden, and agents' commits are as yours. |
| Account | Settings › Agents › Git | The GitHub account that commits and signs. **Choose…** asks for its GitHub login. Zero uses the account's name and noreply email. The row then shows the login, name and email, and the button reads **Change…**. |
| Signing key | Settings › Agents › Git | The private key agents sign with. It must have no passphrase. **Choose…** picks the file. **Replace…** picks another. A pill shows **On** and the login when the key is one of the account's signing keys on GitHub, so commits show as Verified. It shows **Not on** and the login when you still need to add it there. |
| Credit you as co-author | Settings › Agents › Git | Off, the default: you stay the author, and the agents' account is the committer. On: the agents' account is both author and committer, and Zero adds a `Co-authored-by` trailer for you to new commits. The repository's own hooks run first. An amend doesn't add a second trailer. |
| Your name and email | Settings › Agents › Git | Shown while **Credit you as co-author** is on. The name and email in the trailer. **Set…** changes them. Left blank, Zero uses each repository's `user.name` and `user.email`. If neither has them, the commit stops and asks you to set them. |
| Only in these folders | Settings › Agents › Only in these folders | Keeps the agents' account, and their GitHub token, to these folders and the folders inside them. With no folders added, it reads **Every folder**, the default. **Add folder…** adds one. Its **⋯** menu has **Remove…**, which asks again in its row. Shown while the agents' own account or their GitHub token is on. |

The agents' GitHub token and how they push are on the GitHub page, under **Agents**.

## Accounts and models

The page has a section for each agent, **Claude Code**, **Codex** and **OpenCode**, with the accounts it runs as and two buttons:

- **Add account**: sign in with Claude or ChatGPT in your browser, or add an API key. For OpenCode, pick the provider of the key: OpenCode Go, Anthropic, OpenAI or OpenRouter.
- **Add model…**: add a model that the agent doesn't list yet, by its id and the name to show in the model picker. The model picker's **Add model…** opens the same step. Added models are listed under the accounts, each with **Remove…** in its **⋯** menu.

Click an account to open it in place: how much it has used of each usage window, when each resets, and its activity by day. Its **⋯** menu has **Rename** and **Remove…**. Claude accounts also have **Switch to a browser sign-in** or **Switch to a token**. [Accounts and models](/docs/accounts-and-models) covers all of this in detail.

## Workspaces

Each row has a workspace's icon and name, and a **⋯** menu with **Edit…** and **Delete…**. **Delete…** asks again in its row: **Delete** deletes it, and its tasks are Zero's again. **Cancel** keeps it. Drag a row up or down to change the order, here and on the window's rail. The **Zero** workspace is always there: it can't be deleted or renamed.

**Add workspace…**, beside the page's title, opens the **New workspace** page, as the **+** on the window's rail does. Editing a workspace has its **Name**, **Icon**, **Colour**, **Plain answers** and the **MCP servers** its tasks get.

| Setting | Where | What it does |
|---|---|---|
| Projects | Settings › Workspaces › Projects | The folders that **New task** offers. **Add folder** adds one or more. A folder's **⋯** menu has **Rename…**, **Show in Finder** and **Remove…**, which asks again in its row. **Rename…** changes the name Zero shows for it. Empty by default. |

See [Workspaces and folders](/docs/workspaces-and-folders).

## GitHub

| Setting | Where | What it does |
|---|---|---|
| Connection | Settings › GitHub › Connection | Zero uses the GitHub CLI and the account it's signed in to. Until then, the page opens on **Connect GitHub**, with `gh auth login` to run in a terminal, and **Check again**. |
| Link pull requests and commits | Settings › GitHub › Links | `repo#123`, `#123` and commit hashes in messages open on GitHub. On by default. |
| Give agents their own GitHub token | Settings › GitHub › Agents | Limits what agents' `gh` commands and pushes can reach. Turning it on without a saved token opens **Agents' GitHub token**. The dialog lists the permissions to give: Contents and Pull requests read and write, Checks and Actions read, and no Administration. **Create a token on GitHub** opens GitHub's page for a fine-grained token. Choose only the repositories agents need. Zero keeps the token in your Keychain. The token applies only in the folders of **Settings › Agents › Only in these folders**. Off by default. |
| Token | Settings › GitHub › Agents | Shown once a token is saved: its GitHub owner, and its expiry when GitHub reports one. **Replace…** saves another. Its **⋯** menu has **Remove…**, which asks again in its row: **Remove** deletes the token and turns it off. |
| Push with the GitHub CLI's sign-in | Settings › GitHub › Agents | Agents push to GitHub over HTTPS with the GitHub CLI's sign-in, instead of SSH, which may wait on your own key. Works only while **Agents commit as their own account** is on in Git. While the agents' token is on, it stays on and reads **The token pushes over HTTPS.** Off by default. |
| Following | Settings › GitHub › Following | The pull requests agents follow. Shown once GitHub is connected. |

## Linear

| Setting | Where | What it does |
|---|---|---|
| Connection | Settings › Linear › Connection | Until Linear is connected, the page opens on **Connect Linear**: **Connect** signs in in your browser. Kept on this Mac. The row's **Disconnect** button removes it. |
| Link issues | Settings › Linear › Links | Issue keys such as `ABC-123` in messages open the issue. On by default. |
| Open issues in the Linear app | Settings › Linear › Links | Opens issues in Linear's app instead of the browser. On by default. Turned off and greyed out when Linear's app isn't installed or **Link issues** is off. |
| Let agents make changes | Settings › Linear › Agents | Agents read Linear through Zero with `zero linear`. When this is on, they can also change it, and you approve each change first. Zero asks Linear for write access only while this is on, so disconnect and connect Linear again after you change it: a dialog says so as you change it. Only Zero's app can change this setting. Off by default. |
| Following | Settings › Linear › Following | The issues agents follow. Shown once Linear is connected. |

## Slack

| Setting | Where | What it does |
|---|---|---|
| Workspaces | Settings › Slack › Workspaces | The Slack workspaces Zero is connected to. Their channels and message links open in Slack. **Connect Slack…** adds one. Until one is connected, the page opens on **Connect Slack**, and **Connect…** opens its steps. Each workspace's row has a **Disconnect** button that removes it. |
| Let agents post | Settings › Slack › Agents | Agents read Slack through Zero with `zero slack`. When this is on, they can also post, and you approve each post first. Zero's Slack app has the `chat:write` scope only while this is on. After you change it, add or remove `chat:write` in the app's **User Token Scopes** in Slack, reinstall the app and connect Slack again with the new token. A dialog says so as you change it. Only Zero's app can change this setting. Off by default. |
| Following | Settings › Slack › Following | The threads and channels agents follow. Shown once Slack is connected. |

To stop a follow, point at its row under **Following** and click **×**, **Unfollow**. Click the task's name to open the task. A task's own follows are also in its details pane, under **Follows**. [Following and integrations](/docs/following-and-integrations) explains connecting each service and the rows.

## MCP servers

Set up an MCP server here once, and Zero gives it to your tasks as they start, in every agent. **Add server…**, beside the **Servers** heading, opens the form. Each server's row shows the workspaces it's limited to (one name, or how many, named on hover; nothing for every workspace), a switch, and a **⋯** menu with **Edit…** and, for a running command, **Reload in running tasks**. In the form, **Start when first used** keeps a command's server stopped until a task first calls it. Until then, Zero answers from what the server said last time.

**Claude Code's servers** lists the servers in Claude Code's own settings, one row each, with its projects or **Every project** under its name. Point at the name for its command or address. One that needs you to sign in shows **Needs sign-in** and **Sign in**, which opens its sign-in page in your browser. One that isn't in Zero yet shows **Add to Zero** (in its **⋯** menu while it needs a sign-in), which opens the form with the server's settings filled in. Save it, and Zero gives it to every task in every agent and account. [Browsers and MCP servers](/docs/browsers-and-mcp) explains every field.

## Browsers

| Setting | Where | What it does |
|---|---|---|
| Open links in | Settings › Browsers › Side panel | Where links you click in Zero open: **Local in the side panel** (development addresses in the task's side panel, the rest in the default browser), **Side panel** or **Default browser**. <kbd>⌥</kbd>-click opens a link in the other place. Default: **Local in the side panel**. |
| Chrome | Settings › Browsers › Agents' browsers | Lets agents use Chrome, each task in tabs of its own. **Set up** installs the extension's files, shows them in Finder and opens Chrome's Extensions page. The row shows whether it's connected. |
| Firefox Developer Edition | Settings › Browsers › Agents' browsers | Zero opens it under remote control when an agent asks for Firefox. **Open** opens it now. Shows **Connected** while it's under Zero's control. |
| Safari | Settings › Browsers › Agents' browsers | A signed-out Safari window, for comparing how a page looks in each browser. **Open** checks that it works. |
| Blocked sites | Settings › Browsers › Blocked sites | Sites that no task can use. Type one in **Add a site, such as bank.com** and press <kbd>Return</kbd>. To take a site off, choose **Remove…** in its **⋯** menu, then **Remove** in its row. Empty by default. |

[Browsers and MCP servers](/docs/browsers-and-mcp) explains each browser and how agents use it.

## Remembered without a setting

Zero also remembers these as you use it:

- How wide you dragged the sidebars. One width counts for all of them.
- The agent and project you last picked for a new task, and the model and effort you last picked for each agent.
- How the tasks sidebar is sorted, the order you dragged tasks into, and which tasks have their workers folded.
- The workspace the window shows, and whether a task's details pane is open.
- Your unsent drafts, and where you scrolled to in each conversation.
- The names you gave agents and their order in the control bar.
- Whether **Advanced** is open on the Agents page.
