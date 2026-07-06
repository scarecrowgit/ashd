{ ... }:

{
  home-manager.sharedModules = [
    (_: {
      programs.yazi = {
        enable = true;

        theme = {
          manager = {
            cwd             = { fg = "#cba6f7"; };
            hovered         = { fg = "#1e1e2e"; bg = "#cba6f7"; };
            preview_hovered = { underline = true; };

            find_keyword  = { fg = "#f9e2af"; italic = true; };
            find_position = { fg = "#fab387"; bg = "reset"; italic = true; };

            marker_copied   = { fg = "#a6e3a1"; bg = "#a6e3a1"; };
            marker_cut      = { fg = "#f38ba8"; bg = "#f38ba8"; };
            marker_selected = { fg = "#cba6f7"; bg = "#cba6f7"; };

            tab_active   = { fg = "#1e1e2e"; bg = "#cba6f7"; };
            tab_inactive = { fg = "#cdd6f4"; bg = "#313244"; };
            tab_width    = 1;

            count_copied   = { fg = "#1e1e2e"; bg = "#a6e3a1"; };
            count_cut      = { fg = "#1e1e2e"; bg = "#f38ba8"; };
            count_selected = { fg = "#1e1e2e"; bg = "#cba6f7"; };

            border_symbol = "│";
            border_style  = { fg = "#7f849c"; };
          };

          status = {
            separator_open  = "";
            separator_close = "";
            separator_style = { fg = "#45475a"; bg = "#45475a"; };

            mode_normal = { fg = "#1e1e2e"; bg = "#cba6f7"; bold = true; };
            mode_select = { fg = "#1e1e2e"; bg = "#a6e3a1"; bold = true; };
            mode_unset  = { fg = "#1e1e2e"; bg = "#f2cdcd"; bold = true; };

            progress_label  = { bold = true; };
            progress_normal = { fg = "#89b4fa"; bg = "#1e1e2e"; };
            progress_error  = { fg = "#f38ba8"; bg = "#1e1e2e"; };

            perm_type  = { fg = "#89b4fa"; };
            perm_read  = { fg = "#f9e2af"; };
            perm_write = { fg = "#f38ba8"; };
            perm_exec  = { fg = "#a6e3a1"; };
            perm_sep   = { fg = "#585b70"; };
          };

          input = {
            border   = { fg = "#cba6f7"; };
            title    = {};
            value    = {};
            selected = { reversed = true; };
          };

          select = {
            border   = { fg = "#cba6f7"; };
            active   = { fg = "#fab387"; };
            inactive = {};
          };

          tasks = {
            border  = { fg = "#cba6f7"; };
            title   = {};
            hovered = { underline = true; };
          };

          which = {
            mask            = { bg = "#313244"; };
            cand            = { fg = "#89dceb"; };
            rest            = { fg = "#6c7086"; };
            desc            = { fg = "#cba6f7"; };
            separator       = "  ";
            separator_style = { fg = "#45475a"; };
          };

          completion = {
            border   = { fg = "#cba6f7"; };
            active   = { bg = "#313244"; };
            inactive = {};
          };

          spot = {
            border = { fg = "#cba6f7"; };
            title  = {};
          };

          notify = {
            title_info  = { fg = "#a6e3a1"; };
            title_warn  = { fg = "#f9e2af"; };
            title_error = { fg = "#f38ba8"; };
          };
        };
      };
    })
  ];
}
