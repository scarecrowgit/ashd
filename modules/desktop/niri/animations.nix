# Short and critically damped: nothing bounces.
{ ... }:

''
  animations {
      window-open {
          duration-ms 150
          curve "ease-out-expo"
      }
      window-close {
          duration-ms 150
          curve "ease-out-quad"
      }
      horizontal-view-movement { spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }
      window-movement { spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }
      window-resize { spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }
      workspace-switch { spring damping-ratio=1.0 stiffness=1000 epsilon=0.0001; }
      config-notification-open-close { spring damping-ratio=1.0 stiffness=1000 epsilon=0.001; }
      overview-open-close { spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }
      // Compositor dialogs follow the same rules (design: anything that appears is a short
      // tween, exits a third faster, springs are critically damped) instead of niri's defaults.
      exit-confirmation-open-close { spring damping-ratio=1.0 stiffness=1000 epsilon=0.001; }
      screenshot-ui-open {
          duration-ms 150
          curve "ease-out-expo"
      }
      recent-windows-close {
          duration-ms 100
          curve "ease-out-quad"
      }
      // The fork's canvas: pan / fly-to and zoom (design motion tokens, ashd/tokens/tokens.json).
      canvas-pan { spring damping-ratio=1.0 stiffness=500 epsilon=0.0001; }
      // Keyboard zoom; a held key retargets it and keeps its speed.
      canvas-zoom { spring damping-ratio=1.0 stiffness=600 epsilon=0.0001; }
      // Mod+scroll zoom: every notch retargets it and keeps its speed; higher stiffness =
      // snappier (keep damping-ratio >= 1.0: no overshoot past the zoom limits).
      canvas-wheel-zoom { spring damping-ratio=1.0 stiffness=1200 epsilon=0.0001; }
  }
''
