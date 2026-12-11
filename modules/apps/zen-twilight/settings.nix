let
  lock-false = {
    Value = false;
    Status = "locked";
  };
  lock-true = {
    Value = true;
    Status = "locked";
  };
in
{
  # Single toolbar (URL bar in the sidebar), as on the MacBook
  "zen.view.use-single-toolbar" = true;
  "zen.view.compact.hide-tabbar" = true;

  "zen.watermark.enabled" = false;
  "zen.welcome-screen.seen" = true;
  "zen.theme.glass-morph" = false;
  "zen.theme.transparent" = false;
  "browser.tabs.allow_transparent_browser" = false;
  # Synced from the MacBook profile
  "zen.view.window.scheme" = 0; # 0 = dark, 1 = light, 2 = follow system
  "zen.library.media.enabled" = true;
  "sidebar.visibility" = "hide-launcher";

  # enable custom userchrome
  "toolkit.legacyUserProfileCustomizations.stylesheets" = true;
  "svg.context-properties.content.enabled" = true;
  "layout.css.color-mix.enabled" = true;
  "browser.tabs.delayHidingAudioPlayingIconMS" = 0;
  "layout.css.backdrop-filter.enabled" = true;
  "browser.newtabpage.activity-stream.improvesearch.handoffToAwesomebar" = false;
  "privacy.userContext.enabled" = true;
  "privacy.userContext.ui.enabled" = true;
  "privacy.userContext.longPressBehavior" = 2;

  # Smooth Scroll
  "general.smoothScroll" = true;
  "general.smoothScroll.lines.durationMaxMS" = 125;
  "general.smoothScroll.lines.durationMinMS" = 125;
  "general.smoothScroll.mouseWheel.durationMaxMS" = 200;
  "general.smoothScroll.mouseWheel.durationMinMS" = 100;
  "general.smoothScroll.msdPhysics.enabled" = true;
  "general.smoothScroll.other.durationMaxMS" = 125;
  "general.smoothScroll.other.durationMinMS" = 125;
  "general.smoothScroll.pages.durationMaxMS" = 125;
  "general.smoothScroll.pages.durationMinMS" = 125;
  "mousewheel.min_line_scroll_amount" = 30;
  "mousewheel.system_scroll_override_on_root_content.enabled" = true;
  "mousewheel.system_scroll_override_on_root_content.horizontal.factor" = 175;
  "mousewheel.system_scroll_override_on_root_content.vertical.factor" = -175;
  "toolkit.scrollbox.horizontalScrollDistance" = 6;
  "toolkit.scrollbox.verticalScrollDistance" = 2;

  # Commented because we are using adguard + cloudflare dns in modules/core/dns.nix
  # "network.trr.mode" = 3; # 2 if your havng DNS problems
  # "network.trr.custom_uri" = "https://dns.quad9.net/dns-query";
  # "network.trr.uri" = "https://dns.quad9.net/dns-query";

  # Remove trackers
  "privacy.purge_trackers.enabled" = lock-true;
  "privacy.trackingprotection.enabled" = lock-true;
  "privacy.trackingprotection.fingerprinting.enabled" = lock-true;
  "privacy.resistFingerprinting" = lock-true;
  "privacy.trackingprotection.socialtracking.enabled" = lock-true;
  "privacy.trackingprotection.cryptomining.enabled" = lock-true;
  "privacy.globalprivacycontrol.enabled" = lock-true;
  "privacy.globalprivacycontrol.functionality.enabled" = lock-true;
  "privacy.donottrackheader.enabled" = lock-true;
  "privacy.donottrackheader.value" = 1;
  "privacy.query_stripping.enabled" = lock-true;
  "privacy.query_stripping.enabled.pbmode" = lock-true;

  # Clear on shutdown (Only locks the options to true. Manually enable in firefox settings)
  "privacy.sanitize.sanitizeOnShutdown" = lock-true;
  "privacy.clearOnShutdown.cache" = lock-true;
  "privacy.clearOnShutdown.cookies" = lock-true;
  "privacy.clearOnShutdown.downloads" = lock-true;
  "privacy.clearOnShutdown.formdata" = lock-true;
  "privacy.clearOnShutdown.history" = lock-true;
  "privacy.clearOnShutdown.offlineApps" = lock-true;
  "privacy.clearOnShutdown.sessions" = lock-true;
  "privacy.clearOnShutdown.siteSettings" = lock-true;

  # Block telemetry
  "toolkit.telemetry.enabled" = lock-false;
  "toolkit.telemetry.unified" = lock-false;
  "toolkit.telemetry.server" = "data:,";
  "toolkit.telemetry.archive.enabled" = lock-false;
  "toolkit.telemetry.newProfilePing.enabled" = lock-false;
  "toolkit.telemetry.shutdownPingSender.enabled" = lock-false;
  "toolkit.telemetry.updatePing.enabled" = lock-false;
  "toolkit.telemetry.bhrPing.enabled" = lock-false;
  "toolkit.telemetry.coverage.opt-out" = lock-true;
  "toolkit.telemetry.firstShutdownPing.enabled" = lock-false;
  "browser.newtabpage.activity-stream.telemetry" = lock-false;
  "browser.ping-centre.telemetry" = lock-false;

  # Block more unwanted stuff
  "dom.block_multiple_popups" = lock-true;
  "browser.privatebrowsing.forceMediaMemoryCache" = lock-true;
  "browser.contentblocking.category" = {
    Value = "strict";
    Status = "locked";
  };
  "browser.search.suggest.enabled" = lock-false;
  "browser.search.suggest.enabled.private" = lock-false;
  "privacy.popups.disable_from_plugins" = 3;
  "extensions.pocket.enabled" = lock-false;
  "browser.newtabpage.activity-stream.section.highlights.includePocket" = lock-false;
  "browser.newtabpage.activity-stream.feeds.section.topstories" = lock-false;
  "browser.newtabpage.activity-stream.feeds.topsites" = lock-false;
  "browser.newtabpage.activity-stream.showSponsored" = lock-false;
  "browser.newtabpage.activity-stream.showSponsoredTopSites" = lock-false;
  "layout.word_select.eat_space_to_next_word" = lock-false;
  "browser.shell.checkDefaultBrowser" = lock-false;
  "signon.rememberSignons" = lock-false;
  "toolkit.coverage.opt-out" = lock-true;
  "toolkit.coverage.endpoint.base" = "";
  "experiments.supported" = lock-false;
  "experiments.enabled" = lock-false;
  "experiments.manifest.uri" = "";
  "datareporting.healthreport.uploadEnabled" = lock-false;
  "datareporting.healthreport.service.enabled" = lock-false;
  "datareporting.policy.dataSubmissionEnabled" = lock-false;
  "breakpad.reportURL" = "";
  "browser.tabs.crashReporting.sendReport" = lock-false;
  "browser.crashReports.unsubmittedCheck.autoSubmit2" = lock-false;
  "browser.formfill.enable" = lock-false;
  "extensions.formautofill.addresses.enabled" = lock-false;
  "extensions.formautofill.available" = "off";
  "extensions.formautofill.creditCards.available" = lock-false;
  "extensions.formautofill.creditCards.enabled" = lock-false;
  "extensions.formautofill.heuristics.enabled" = lock-false;
  "app.normandy.enabled" = lock-false;
  "app.normandy.api_url" = "";
  "dom.webnotifications.enabled" = lock-false;
  "dom.webnotifications.serviceworker.enabled" = lock-false;

  # Permissions
  # 0=always ask (default), 1=allow, 2=block
  "permissions.default.geo" = 2;
  "permissions.default.camera" = 2;
  "permissions.default.microphone" = 0;
  "permissions.default.desktop-notification" = 2;
  "permissions.default.xr" = 2; # Virtual Reality

  # General settings
  "ui.key.accelKey" = 17; # Set CTRL as master key
  "intl.locale.requested" = "en-GB,en-US";
  "browser.tabs.inTitlebar" = 0;
  "browser.aboutConfig.showWarning" = lock-false;
  "browser.aboutwelcome.enabled" = lock-false;
  "browser.tabs.firefox-view" = lock-false;
  "browser.startup.homepage_override.mstone" = "ignore";
  "trailhead.firstrun.didSeeAboutWelcome" = lock-true; # Disable welcome splash
  "browser.newtab.url" = "about:blank";
  "browser.newtabpage.activity-stream.enabled" = lock-false;
  "browser.newtabpage.enhanced" = lock-false;
  "browser.newtabpage.introShown" = lock-true;
  "browser.newtabpage.pinned" = false;
  "browser.bookmarks.defaultLocation" = "toolbar";
  "browser.startup.page" = 3;
  "app.shield.optoutstudies.enabled" = lock-false;
  "dom.security.https_only_mode" = lock-true;
  "dom.security.https_only_mode_ever_enabled" = lock-true;
  "identity.fxaccounts.enabled" = lock-false;
  "app.update.auto" = false;
  "browser.startup.homepage" = "";
  "browser.bookmarks.restore_default_bookmarks" = false;
  "browser.ctrlTab.recentlyUsedOrder" = false;
  "browser.discovery.enabled" = false;
  "browser.laterrun.enabled" = false;
  "browser.newtabpage.activity-stream.asrouter.userprefs.cfr.addons" = false;
  "browser.newtabpage.activity-stream.asrouter.userprefs.cfr.features" = false;
  "browser.newtabpage.activity-stream.feeds.snippets" = false;
  "browser.newtabpage.activity-stream.improvesearch.topSiteSearchShortcuts.havePinned" = "";
  "browser.newtabpage.activity-stream.improvesearch.topSiteSearchShortcuts.searchEngines" = "";
  "browser.protections_panel.infoMessage.seen" = lock-true;
  "browser.ssb.enabled" = true;
  "browser.toolbars.bookmarks.visibility" = "always"; # always, never, newtab
  #"browser.urlbar.placeholderName" = "Google";
  "browser.urlbar.suggest.topsites" = lock-false;
  "browser.urlbar.suggest.openpage" = lock-false;
  "browser.urlbar.suggest.recentsearches" = lock-false;
  "datareporting.policy.dataSubmissionEnable" = false;
  "datareporting.policy.dataSubmissionPolicyAcceptedVersion" = 2;

  "extensions.screenshots.disabled" = lock-true;
  "extensions.getAddons.showPane" = lock-false;
  "extensions.htmlaboutaddons.recommendations.enabled" = lock-false;
  # Explicitly back to Zen's own default theme. Forcing Firefox's classic
  # "compact dark" lightweight theme conflicts with Zen's own theme engine/
  # userChrome.css (black-on-dark, broken colors in both light and dark).
  # This has to be an explicit value, not just absent: user.js only
  # overwrites prefs.js for keys it actually declares, so merely removing
  # the override left the broken value sitting in the live profile.
  # Zen has its own appearance system (see zen.theme.* above) — a real dark
  # UI needs a Zen-native setting, not the classic theme prefs.
  "extensions.activeThemeID" = "default-theme@mozilla.org";
  # "extensions.update.enabled" = false;
  "extensions.webcompat.enable_picture_in_picture_overrides" = true;
  "extensions.webcompat.enable_shims" = true;
  "extensions.webcompat.perform_injections" = true;
  "extensions.webcompat.perform_ua_overrides" = true;

  "extensions.autoDisableScopes" = {
    Value = 0;
    Status = "locked";
  };
  "extensions.enabledScopes" = {
    Value = 15;
    Status = "locked";
  };
  "extensions.allowPrivateBrowsingByDefault" = lock-true;
  "extensions.webextensions.restrictedDomains" = {
    Value = "";
    Status = "locked";
  };

  # Do not tell what plugins we have enabled: https://mail.mozilla.org/pipermail/firefox-dev/2013-November/001186.html
  "plugins.enumerable_names" = "";
  "plugin.state.flash" = 0;
  "browser.search.update" = false;
  "extensions.getAddons.cache.enabled" = lock-false;
  "extensions.ui.sitepermission.hidden" = lock-true;
  "extensions.ui.locale.hidden" = lock-true;

  # Toolbar layout mirrored from the MacBook profile: every extension lives in
  # the extensions menu, sidebar gets compact-mode toggle + library/spaces.
  "browser.uiCustomization.state" = builtins.toJSON {
    currentVersion = 28;
    newElementCount = 3;
    placements = {
      widget-overflow-fixed-list = [ ];
      unified-extensions-area = [
        "ublock0_raymondhill_net-browser-action"
        "firefox_tampermonkey_net-browser-action"
        "_c4b582ec-4343-438c-bda2-2f691c16c262_-browser-action"
        "_446900e4-71c2-419f-a6a7-df9c091e268b_-browser-action"
        "browser-agent-bridge_1jehuang_github_io-browser-action"
        "sponsorblocker_ajay_app-browser-action"
        "_762f9885-5a13-4abd-9c77-433dcd38b8fd_-browser-action"
        "frankerfacez_frankerfacez_com-browser-action"
        "firefox_betterttv_net-browser-action"
        "suziwen1_gmail_com-browser-action"
        "queryamoid_kaply_com-browser-action"
      ];
      nav-bar = [
        "back-button"
        "forward-button"
        "stop-reload-button"
        "customizableui-special-spring1"
        "vertical-spacer"
        "urlbar-container"
        "customizableui-special-spring2"
        "unified-extensions-button"
        "reset-pbm-toolbar-button"
      ];
      toolbar-menubar = [ "menubar-items" ];
      TabsToolbar = [
        "tabbrowser-tabs"
        "smartwindow-group-tabs-button"
        "ai-window-toggle"
        "zen-media-controls-toolbar"
        "customizableui-special-spring3"
      ];
      vertical-tabs = [ ];
      PersonalToolbar = [ "personal-bookmarks" ];
      zen-sidebar-top-buttons = [ "zen-toggle-compact-mode" ];
      zen-sidebar-foot-buttons = [
        "zen-library-button"
        "zen-workspaces-button"
        "zen-create-new-button"
      ];
    };
  };
}
