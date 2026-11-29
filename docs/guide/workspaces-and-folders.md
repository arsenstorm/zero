---
title: "Workspaces and folders"
description: "Keep tasks apart by workspace, and tell Zero which folders your projects are in."
order: 6
---

Workspaces keep your tasks apart by who they're for, such as your own projects and your job. Projects are the folders your tasks start in. **Settings › Agents › Git** sets how agents commit in them.

Open Settings with <kbd>⌘</kbd> <kbd>,</kbd> or the gear at the foot of the window's left rail.

## What a workspace is for

Each task belongs to one workspace. The window's tasks sidebar, the board, **All tasks**, and the control bar show only the tasks of the workspace you're looking at. **Later**, **Scratchpads** and **Loops** show only that workspace's items.

Switching changes only what you see. Tasks in every workspace keep running, and their asks still reach your inbox.

Zero always has a workspace called **Zero**, which you can't rename or delete. A task is in the Zero workspace unless it started in another workspace or you moved it.

These things act on the workspace you're looking at:

- **New task** starts tasks in the workspace you're in.
- The workers a task starts go into its workspace.
- <kbd>⌘</kbd> <kbd>1</kbd> to <kbd>⌘</kbd> <kbd>9</kbd> open that workspace's first nine tasks.
- A note, pad or loop you make goes into that workspace. One an agent makes goes into its task's workspace.
- **Pause all tasks** and **Resume paused tasks**, in the sliders menu beside the sidebar's **Tasks** heading, act on that workspace's tasks only.

A workspace can also have MCP servers for its own tasks only. See [Browsers and MCP servers](/docs/browsers-and-mcp).

## Create a workspace

From the window:

1. Click **+**, **New workspace**, under the workspaces' buttons on the rail.
2. Type a **Name**, and pick an **Icon** and a **Colour**. Under **Plain answers**, turn off **Short sentences and plain words** if its tasks shouldn't use them. While **Plain answers** is off in **Settings › Agents**, the switch is off and can't be changed. Pick the **MCP servers** its tasks get. The preview shows how the workspace will look on the rail.
3. Click **Create workspace**, or press <kbd>Return</kbd>. Zero shows the new workspace and opens its **New task** page. **Cancel**, or <kbd>Esc</kbd>, goes back to where you were.

Servers that every workspace gets aren't listed: the page says **Some MCP servers are already available in every workspace.** **Configure**, beside **MCP servers**, opens **Settings › MCP servers**. While you have fewer than nine workspaces, the page also says which <kbd>⌥</kbd> key will show the new one.

From Settings, go to **Settings › Workspaces** and click **Add workspace…**. It opens the same **New workspace** page.

A new workspace gets the first icon in the grid until you pick another.

## Switch workspace

- **In the window**: click the workspace's button on the rail, or press <kbd>⌥</kbd> <kbd>1</kbd> to <kbd>⌥</kbd> <kbd>9</kbd> for the first nine, in the rail's order. Point at its button to see its name and keys. A bar at the rail's edge, in the workspace's colour, marks the workspace you're looking at, and its icon is filled. A red dot on a workspace's button means a task there needs you. Clicking the button of the workspace you're looking at takes you back to its tasks, from its Later, Scratchpads or Loops.
- **In the control bar**: click the workspace's icon, below the inbox. The icon shows only when you have more than one workspace.

Each workspace reopens the task you last had open in it, or its **New task** page. When you open a task from another workspace, for example from the inbox or a notification, the window goes to that task's workspace.

## Change a workspace's name, icon, colour or servers

1. Go to **Settings › Workspaces**.
2. Click the workspace's **⋯** and choose **Edit…**, or double-click its row. In the window, you can also right-click the workspace's button on the rail and choose **Edit** and its name. The same menu has **New workspace** and **Workspace settings**.
3. Change its **Name**, pick an **Icon** from the grid, pick a **Colour**, or tick the **MCP servers** its tasks get. Servers that every workspace gets aren't listed: the form says **Some MCP servers are already available in every workspace.** Add and change servers in **Settings › MCP servers**, or click **Configure** beside **MCP servers**. The **Zero** workspace has no **Name** field, as it can't be renamed.
4. Click **Save**.

The icon shows on the workspace's button on the rail, in the control bar and in Settings. Zero's own workspace shows Zero's mark until you pick an icon for it. With no colour, the default, the icon looks like the rail's other buttons. With a colour, it shows in white on a tile of that colour.

## Change the order of workspaces

Drag a workspace's button up or down the rail, or drag its row in **Settings › Workspaces**. Both take the same order, and <kbd>⌥</kbd> <kbd>1</kbd> to <kbd>⌥</kbd> <kbd>9</kbd> follow it.

## Delete a workspace

In **Settings › Workspaces**, click the workspace's **⋯** and choose **Delete…**. Then click **Delete** in its row, or **Cancel**. Zero doesn't delete its tasks: they move to the Zero workspace.

## Move a task to another workspace

Right-click the task in the tasks sidebar, point at **Workspace** and choose the workspace. A tick marks the one it's in. **Workspace** shows only when you have more than one workspace, and not on a worker. The task's workers go with it.

## Add your projects

Tasks start in a project: a folder on your Mac that you added to Zero. Every workspace shares the same projects.

1. Go to **Settings › Workspaces**.
2. Next to **Projects**, click **Add folder**.
3. Choose one or more folders and click **Open**.

Your projects then show in the project chip on the **New task** page. Until you add one, that page says **Add a project in Settings › Workspaces** in place of its chips.

Each project shows with its folder's name. Point at a name to see the folder's full path. A row's **⋯** menu has:

| Item | What it does |
|---|---|
| **Rename…** | Gives the project a name of its own in Zero, used in the project chip and a task's **Where**. Zero doesn't rename the folder. Clear the name to go back to the folder's own. |
| **Show in Finder** | Shows the folder in Finder. |
| **Remove…** | Asks again in the row, then takes the folder off the list. The folder and its files stay on your Mac, and tasks that already run there continue. |

## Set how agents commit

**Settings › Agents › Git** gives your agents a Git identity of their own. When it's on, the identity you set here commits and signs their commits. You stay the author unless you turn on **Credit you as co-author**.

So nothing waits on your own signing key: agents commit and push while your key is locked or you're away. Only the agents' processes get this identity. Your own Git settings and your own terminal keep yours.

| Setting | Where | What it does |
|---|---|---|
| Agents commit as their own account | Settings › Agents › Git | Turns the agents' identity on. Off by default. While it's off, the other rows are hidden. |
| Account | Settings › Agents › Git | The GitHub account that commits and signs. Click **Choose…** or **Change…**, type the account's login and click **Use**. Its name and GitHub's noreply email become the committer. |
| Signing key | Settings › Agents › Git | The private key the agents sign with. It must have no passphrase. Click **Choose…** or **Replace…** and pick the key file. A pill shows **On** and the login when the key is one of the account's signing keys on GitHub, so commits show as Verified. **Not on** means you still need to add it to the account as a signing key. |
| Credit you as co-author | Settings › Agents › Git | On: the agents' account is the author too, and Zero adds a `Co-authored-by` trailer for you. **Your name and email**, with **Set…**, sets the name and email in it. Left blank, Zero uses each repository's `user.name` and `user.email`. Off by default: you stay the author. |
| Only in these folders | Settings › Agents › Only in these folders | Keeps the agents' identity, and their GitHub token, to these folders and the folders inside them. Click **Add folder…** to add one. A folder's **⋯** menu has **Remove…** to take it off. With no folders added, it reads **Every folder**, and agents in all folders commit this way. |

The identity applies only when it's on and both an account and a signing key are set.

How agents push, and a GitHub token of their own, are in **Settings › GitHub › Agents**. See [Settings](/docs/settings#github).
