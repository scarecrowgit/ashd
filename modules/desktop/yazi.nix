{ ... }:

{
  home-manager.sharedModules = [
    ({ pkgs, ... }: {
      programs.yazi = {
        enable = true;
        # Keep the legacy `yy` shell wrapper; silences the stateVersion < 26.05 default-change warning
        shellWrapperName = "yy";

        theme = {
          manager = {
            cwd             = { fg = "#c9b890"; };
            hovered         = { fg = "#19120e"; bg = "#c9b890"; };
            preview_hovered = { underline = true; };

            find_keyword  = { fg = "#CB9779"; italic = true; };
            find_position = { fg = "#AC8B7A"; bg = "reset"; italic = true; };

            marker_copied   = { fg = "#ACA097"; bg = "#ACA097"; };
            marker_cut      = { fg = "#978479"; bg = "#978479"; };
            marker_selected = { fg = "#c9b890"; bg = "#c9b890"; };

            tab_active   = { fg = "#19120e"; bg = "#c9b890"; };
            tab_inactive = { fg = "#c5c3c2"; bg = "#444444"; };
            tab_width    = 1;

            count_copied   = { fg = "#19120e"; bg = "#ACA097"; };
            count_cut      = { fg = "#19120e"; bg = "#978479"; };
            count_selected = { fg = "#19120e"; bg = "#c9b890"; };

            border_symbol = "│";
            border_style  = { fg = "#000000"; };
          };

          status = {
            separator_open  = "";
            separator_close = "";
            separator_style = { fg = "#444444"; bg = "#444444"; };

            mode_normal = { fg = "#19120e"; bg = "#c9b890"; bold = true; };
            mode_select = { fg = "#19120e"; bg = "#ACA097"; bold = true; };
            mode_unset  = { fg = "#19120e"; bg = "#B7A699"; bold = true; };

            progress_label  = { bold = true; };
            progress_normal = { fg = "#AF9789"; bg = "#19120e"; };
            progress_error  = { fg = "#978479"; bg = "#19120e"; };

            perm_type  = { fg = "#c5c3c2"; };
            perm_read  = { fg = "#CB9779"; };
            perm_write = { fg = "#978479"; };
            perm_exec  = { fg = "#ACA097"; };
            perm_sep   = { fg = "#6f615b"; };
          };

          input = {
            border   = { fg = "#000000"; };
            title    = {};
            value    = {};
            selected = { reversed = true; };
          };

          select = {
            border   = { fg = "#000000"; };
            active   = { fg = "#CB9779"; };
            inactive = {};
          };

          tasks = {
            border  = { fg = "#000000"; };
            title   = {};
            hovered = { underline = true; };
          };

          which = {
            mask            = { bg = "#444444"; };
            cand            = { fg = "#c5c3c2"; };
            rest            = { fg = "#6f615b"; };
            desc            = { fg = "#c9b890"; };
            separator       = "  ";
            separator_style = { fg = "#444444"; };
          };

          completion = {
            border   = { fg = "#000000"; };
            active   = { bg = "#444444"; };
            inactive = {};
          };

          spot = {
            border = { fg = "#000000"; };
            title  = {};
          };

          notify = {
            title_info  = { fg = "#ACA097"; };
            title_warn  = { fg = "#CB9779"; };
            title_error = { fg = "#6f615b"; };
          };
        };

        settings = {
          open.rules = [
            { mime = "text/*"; use = "edit"; }
            { mime = "image/*"; use = "image"; }
            { mime = "video/*"; use = "video"; }
            { mime = "{audio,application}/*"; use = "video"; }
          ];
          opener = {
            edit  = [{ run = ''nvim "$@"''; desc = "Edit in NVIM"; block = true; }];
            image = [{ run = ''loupe "$@"''; block = true; orphan = true; }];
            video = [{ run = ''mpv "$@"''; desc = "Open with mpv"; }];
          };
        };
      };

      home.packages = [ pkgs.mpv pkgs.loupe ];
    })
  ];
}
