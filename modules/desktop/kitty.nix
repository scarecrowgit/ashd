{ ... }:

{
  # Declaratively theme kitty system-wide without home-manager.
  # KITTY_CONFIG_DIRECTORY makes kitty always load /etc/kitty/kitty.conf and
  # skip the ~/.config search, so it overrides any stale leftover dotfiles.
  environment.sessionVariables.KITTY_CONFIG_DIRECTORY = "/etc/kitty";

  environment.etc."kitty/kitty.conf".text = ''
    # Catppuccin Latte Dark (Mauve) — Managed by nix-new.
    font_family      JetBrainsMono Nerd Font
    font_size        11.0

    # Shell integration is sourced and configured manually
    shell_integration no-rc

    background_opacity 0.95
    confirm_os_window_close 0
    copy_on_select yes
    enable_audio_bell no
    mouse_hide_wait 60
    scrollback_lines 10000
    strip_trailing_spaces smart
    macos_option_as_alt yes
    macos_quit_when_last_window_closed yes
    update_check_interval 0

    # ---- Catppuccin Latte Dark palette ----
    background            #1e1e2e
    foreground            #e6e9ef
    cursor                #8839ef
    cursor_text_color     #1e1e2e
    selection_background  #302d41
    selection_foreground  #eff1f5
    url_color             #1e66f5

    # normal
    color0  #45475a
    color1  #d20f39
    color2  #40a02b
    color3  #df8e1d
    color4  #1e66f5
    color5  #8839ef
    color6  #179299
    color7  #e6e9ef
    # bright
    color8  #7c7f93
    color9  #d20f39
    color10 #40a02b
    color11 #df8e1d
    color12 #7287fd
    color13 #ea76cb
    color14 #04a5e5
    color15 #eff1f5

    # ---- tab bar ----
    tab_bar_style powerline
    tab_powerline_style round
    tab_title_template {index}
    active_tab_background   #8839ef
    active_tab_foreground   #eff1f5
    active_tab_font_style   bold
    inactive_tab_background #1e1e2e
    inactive_tab_foreground #7c7f93
    inactive_tab_font_style normal

    # ---- keymaps (preserved from previous config) ----
    map alt+0 goto_tab 10
    map alt+1 goto_tab 1
    map alt+2 goto_tab 2
    map alt+3 goto_tab 3
    map alt+4 goto_tab 4
    map alt+5 goto_tab 5
    map alt+6 goto_tab 6
    map alt+7 goto_tab 7
    map alt+8 goto_tab 8
    map alt+9 goto_tab 9
    map alt+w copy_and_clear_or_interrupt
    map ctrl+alt+n launch --cwd=current
    map ctrl+shift+left no_op
    map ctrl+shift+right no_op
    map ctrl+t launch --cwd=current --type=overlay tmux-sessionizer
    map ctrl+y paste_from_clipboard
  '';
}
