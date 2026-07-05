{ ... }:

{
  # Declaratively theme kitty system-wide without home-manager.
  # KITTY_CONFIG_DIRECTORY makes kitty always load /etc/kitty/kitty.conf and
  # skip the ~/.config search, so it overrides any stale leftover dotfiles.
  environment.sessionVariables.KITTY_CONFIG_DIRECTORY = "/etc/kitty";

  environment.etc."kitty/kitty.conf".text = ''
    # Neon Amethyst — dark neon purple. Managed by nix-new.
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

    # ---- Neon Amethyst palette ----
    background            #0d0b14
    foreground           #e0d8f5
    cursor               #bd00ff
    cursor_text_color    #0d0b14
    selection_background #2a2340
    selection_foreground #f4eeff
    url_color            #4de0ff

    # normal
    color0  #16121f
    color1  #ff5370
    color2  #4ee6a8
    color3  #f7c744
    color4  #7a5cff
    color5  #bd00ff
    color6  #4de0ff
    color7  #d8cff0
    # bright
    color8  #4a3d63
    color9  #ff7a93
    color10 #6ffcc0
    color11 #ffe08a
    color12 #9d86ff
    color13 #e04dff
    color14 #82ecff
    color15 #f4eeff

    # ---- tab bar ----
    tab_bar_style powerline
    tab_powerline_style round
    tab_title_template {index}
    active_tab_background   #bd00ff
    active_tab_foreground   #0d0b14
    active_tab_font_style   bold
    inactive_tab_background #16121f
    inactive_tab_foreground #7a6ca8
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
