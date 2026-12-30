# Rules for agents in this repository

The ashd desktop: the Rust shell (`ashd/`), its NixOS module (`modules/desktop`) and their
packages. The machines that run it are configured in
[nixos-setup](https://github.com/scarecrowgit/nixos-setup), where this repository is the input
`ashd`. Until 2026-12-31 it was developed there (then called nix-new).

Several agents, on two machines (the desktop `abyss`, the laptop `surface`), may work here at the
same time. These rules keep them out of each other's way and keep work from being lost.

## What goes where

| The change is | It goes to |
| --- | --- |
| the shell, the lock and login screen, the niri config, keybinds | here |
| a value for one machine (outputs, pinned apps, idle times) | `hosts/*` in nixos-setup, through an `ashd.*` option declared here |
| the compositor, File Manager, Activity Monitor | their own repositories (inputs `niri`, `fm-src`, `am-src`) |

Nothing here may name a machine or a user: what differs becomes an option in `modules/desktop`.

## Where to work

- The main checkout stays on `main` and clean. Do not edit files, switch branches or commit there.
- One task = one worktree + one branch, started from a fresh `origin/main`; the branch is just
  `<task>`:

  ```sh
  git fetch origin
  git worktree add <worktrees>/<task>/ashd -b <task> origin/main
  ```

  `<worktrees>` is `~/worktrees` on the laptop and `/mnt/storage/worktrees` on the desktop. A task
  that needs nixos-setup too uses the same task name there.
- Commit after every finished step and push your own branch; never end a turn with uncommitted
  changes. Unfinished work is a `wip: ...` commit on your branch.
- Changes you did not make belong to another session or to the user: do not commit, stash, restore
  or delete them.
- Files move between the machines only through git. `rsync` is for builds only, into a directory of
  its own per task (`~/builds/ashd-<task>` on the desktop), never over a checkout.

## Trying a change in a real system

Before anything is pushed, from a nixos-setup worktree:

```sh
nixos-rebuild test --flake .#<host> --override-input ashd path:<this worktree>
```

## Getting into main

Only when the user has asked for it, one branch at a time:

1. `git fetch origin && git rebase origin/main`
2. check: `nix flake check --no-build`; `cargo test` when `ashd/` changed; both hosts of
   nixos-setup evaluate with `--override-input ashd path:<this worktree>` (heavy work runs on the
   desktop)
3. `git push origin HEAD:main`, never with force. Rejected means someone was first: start again
   from 1.
4. `git pull --ff-only` in the main checkouts, then remove the worktree and the branch.
5. The machines get it through nixos-setup: `nix flake update ashd` there, as its rules say.
