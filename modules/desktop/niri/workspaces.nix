# The scratchpad: exactly one named workspace with `hidden`, which the fork keeps out of
# navigation, rendering, the overview and the window switcher (RICE-FORK.md "Hidden
# workspaces"). `rice scratch hide|show|toggle` moves windows to and from it with the
# fork's hide-window / unhide-window actions; the shell finds it by its `is_hidden` flag,
# so the name only has to be unique.
#
# It keeps its real index (named workspaces are inserted at index 1 of the monitor that
# owns them), which is why binds.nix counts `focus-workspace N` one further.
{ lib, cfg }:

lib.optionalString cfg.scratchpad.enable ''
  workspace "${cfg.scratchpad.name}" {
      hidden
  }
''
