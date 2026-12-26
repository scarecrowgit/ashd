# NixOS VM test of the login screen as a program: greetd starts the real ashd-greeter, which
# draws, takes keys, talks to greetd and PAM and starts a session; after the log out it is back.
# Once for every value of ashd.greeter.theme, each with the design that belongs to it.
#
#   nix build .#checks.x86_64-linux.vm-login -L     # no GPU and no KVM needed, only patience
#
# Its neighbour greeter-pam.nix asks who gets in, with and without the face, through a scripted
# greeter; this one asks whether the drawn greeter works on that same stack (face off, as on
# both hosts). Real here: greetd, the generated /etc/pam.d and greeter.json, ashd-greeter from
# the package, drawing with Vulkan on the processor (lavapipe). Stood in for:
#   - niri, which refuses to run without a GPU (tests/vm.nix): a headless sway hosts the greeter,
#     so greeter-niri.kdl is NOT covered;
#   - the user's session: a script;
#   - fingers: wtype.
{ pkgs, inputs }:

let
  inherit (pkgs) lib;

  session = pkgs.writeShellScript "stand-in-session" ''
    PATH=${lib.makeBinPath [ pkgs.coreutils ]}
    echo "$(id -un) $XDG_SESSION_ID" > /run/stand-in-session/who
    until [ -e /run/stand-in-session/logout ]; do sleep 0.2; done
    rm -f /run/stand-in-session/who
  '';

  # What modules/desktop/session.nix does with niri: host the greeter, end with it.
  swayConfig = pkgs.writeText "greeter-sway.conf" ''
    xwayland disable
    output HEADLESS-1 resolution 640x400
    exec "${greeter}; ${pkgs.sway}/bin/swaymsg exit"
  '';
  greeter = pkgs.writeShellScript "greeter" ''
    PATH=${lib.makeBinPath [ pkgs.coreutils ]}
    echo "start $(id -un) $XDG_SESSION_ID $WAYLAND_DISPLAY $XDG_RUNTIME_DIR" >> /run/greeter-test/log
    ${pkgs.ashd}/bin/ashd-greeter --config "$(cat /run/greeter-test/config)" >> /run/greeter-test/log 2>&1
    echo "exit $?" >> /run/greeter-test/log
  '';
  host = pkgs.writeShellScript "greeter-host" ''
    export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 NO_COLOR=1
    export VK_DRIVER_FILES=$(echo ${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.*.json)
    exec ${pkgs.sway}/bin/sway -c ${swayConfig}
  '';
in
pkgs.testers.runNixOSTest {
  name = "ashd-vm-login";

  node.specialArgs = { inherit inputs; };

  nodes.machine = { config, lib, extendModules, ... }: {
    imports = [
      # The ashd.* options without the rest of the desktop, and the module under test.
      ({ config, lib, pkgs, inputs, ... }@args: removeAttrs (import ../modules/desktop args) [ "imports" ])
      ../modules/desktop/session.nix
    ];

    ashd = {
      enable = true;
      # ashd.greeter.theme is left at its default, null: this one decides.
      theme = "ash";
      greeter.kind = "ashd";
      greeter.sessions = [{ name = "niri"; command = [ "${session}" ]; }];
      package = pkgs.ashd;
      # Named in the generated files only, never run here.
      niriPackage = pkgs.emptyDirectory;
    };
    services.greetd.settings.default_session.command = lib.mkForce "${host}";
    # In the `login` stack of both hosts (modules/desktop/portals.nix).
    services.gnome.gnome-keyring.enable = true;

    # modules/desktop/theme.nix is not imported.
    environment.etc."ashd/theme".text = "ash\n";
    # The greeter.json the module writes for the other values of the option.
    environment.etc."greeter-test/ash.json".text =
      (extendModules { modules = [{ ashd.greeter.theme = "ash"; }]; }).config.environment.etc."ashd/greeter.json".text;
    environment.etc."greeter-test/lumen.json".text =
      (extendModules { modules = [{ ashd.greeter.theme = "lumen"; }]; }).config.environment.etc."ashd/greeter.json".text;
    # A theme that is gone must not keep anybody out.
    environment.etc."greeter-test/moss.json".text =
      lib.replaceStrings [ ''"theme":null'' ] [ ''"theme":"moss"'' ] config.environment.etc."ashd/greeter.json".text;

    fonts.packages = [ pkgs.inter pkgs.jetbrains-mono pkgs.geist-font ];

    users.users.alice = {
      isNormalUser = true;
      uid = 1000;
      password = "right-in-this-vm";
    };
    environment.systemPackages = [ pkgs.grim pkgs.wtype ];
    systemd.tmpfiles.rules = [
      "d /run/greeter-test 0755 greeter greeter - -"
      "f /run/greeter-test/log 0644 greeter greeter - -"
      "f /run/greeter-test/config 0644 root root - /etc/ashd/greeter.json"
      "d /run/stand-in-session 1777 root root - -"
    ];
    virtualisation = {
      memorySize = 2048;
      cores = 4;
    };
  };

  testScript = ''
    import json

    LOG = "/run/greeter-test/log"
    ASH, LUMEN = "111110", "0a0a0a"
    # Everything is drawn and compiled for by the processor, itself perhaps emulated.
    PATIENCE = 1500


    def ok(what):
        print(f"PROVEN {what}")


    def count(text):
        return int(machine.succeed(f"grep -c '{text}' {LOG} || true").strip())


    def wait_count(text, n):
        try:
            machine.wait_until_succeeds(f"[ $(grep -c '{text}' {LOG}) -ge {n} ]", timeout=PATIENCE)
        except Exception:
            print(machine.execute(f"cat {LOG}; journalctl -b --no-pager -u greetd | tail -n 60")[1])
            raise


    def as_greeter(cmd):
        """Run cmd as the greeter user inside the greeter's compositor."""
        _, _, _, display, runtime = machine.succeed(f"grep '^start' {LOG} | tail -n1").split()
        return machine.succeed(f"runuser -u greeter -- env XDG_RUNTIME_DIR={runtime} WAYLAND_DISPLAY={display} {cmd}")


    def greeter_up(n, name, background):
        """The greeter has drawn for the n-th time, in a greeter's session, in the right design."""
        wait_count("first frame presented", n)
        _, user, sid, _, _ = machine.succeed(f"grep '^start' {LOG} | tail -n1").split()
        assert user == "greeter", user
        show = machine.succeed(f"loginctl show-session {sid} -p Class -p Name")
        assert "Class=greeter" in show and "Name=greeter" in show, show
        machine.succeed("pgrep -u greeter ashd-greeter")
        as_greeter("grim -t ppm /run/greeter-test/shot.ppm")
        # A corner without a line of the old grid: the bare background.
        offset = len("P6\n640 400\n255\n") + (5 * 640 + 5) * 3
        corner = "".join(machine.succeed(f"od -An -tx1 -j {offset} -N 3 /run/greeter-test/shot.ppm").split())
        assert corner == background, f"{name}: background {corner}, expected {background}"
        as_greeter(f"grim /run/greeter-test/{name}.png")
        machine.copy_from_machine(f"/run/greeter-test/{name}.png")
        ok(f"{name}: the greeter runs as `greeter` and has drawn, background #{corner}")


    def type_keys(*keys):
        # One keyboard for the whole line: the greeter needs a moment to see it.
        as_greeter("wtype -s 3000 " + " -s 500 ".join(keys) + " -s 3000")


    def cycle(n, name, background, first=False):
        greeter_up(n, name, background)
        failed, authed = count("login failed (wrong password: true)"), count("authenticated as alice")
        user = ["alice", "-k Tab"] if first else []
        type_keys(*user, "wrong", "-k Return")
        wait_count("login failed (wrong password: true)", failed + 1)
        machine.fail("test -e /run/stand-in-session/who")
        assert count("authenticated as") == authed
        ok(f"{name}: a wrong password is refused, no session")
        # the shake is over and a new conversation can start
        machine.sleep(5)
        type_keys("right-in-this-vm", "-k Return")
        wait_count("authenticated as alice", authed + 1)
        machine.wait_until_succeeds("test -s /run/stand-in-session/who", timeout=PATIENCE)
        who, sid = machine.succeed("cat /run/stand-in-session/who").split()
        assert who == "alice", who
        show = machine.succeed(f"loginctl show-session {sid} -p Class -p Name")
        assert "Class=user" in show and "Name=alice" in show, show
        ok(f"{name}: the right password starts alice's session")


    def log_out(config):
        machine.succeed(f"echo {config} > /run/greeter-test/config")
        machine.succeed("touch /run/stand-in-session/logout")
        machine.wait_until_fails("test -e /run/stand-in-session/who", timeout=PATIENCE)
        machine.succeed("rm -f /run/stand-in-session/logout")


    # Without KVM on a busy host a boot takes longer than the driver waits for a shell.
    machine.start()
    machine.wait_for_console_text("Reached target.*Multi-User System")
    machine.wait_for_unit("multi-user.target")

    with subtest("greeter.json for the three values of ashd.greeter.theme"):
        for path, theme in (("/etc/ashd/greeter.json", None), ("/etc/greeter-test/ash.json", "ash"), ("/etc/greeter-test/lumen.json", "lumen")):
            assert json.loads(machine.succeed(f"cat {path}"))["theme"] == theme, path
        ok("greeter.json says null, ash, lumen")

    with subtest("theme null: that of ashd.theme, ash"):
        cycle(1, "null", ASH, first=True)
        log_out("/etc/greeter-test/ash.json")
    with subtest("theme ash"):
        cycle(2, "ash", ASH)
        log_out("/etc/greeter-test/lumen.json")
    with subtest("theme lumen"):
        cycle(3, "lumen", LUMEN)
        log_out("/etc/greeter-test/moss.json")
    with subtest("a theme that does not exist"):
        greeter_up(4, "moss", ASH)
        ok("after three log outs the greeter was back each time")

    with subtest("greetd had nothing to complain about"):
        assert machine.succeed("systemctl show -P NRestarts greetd").strip() == "0"
        journal = machine.succeed("journalctl -b --no-pager -u greetd")
        assert "pam_setcred" not in journal and "pam_open_session" not in journal, journal
        assert "pam_unix(greetd:session): session opened for user alice" in journal
        ok("no restart of greetd, no failed pam_setcred or pam_open_session")
  '';
}
