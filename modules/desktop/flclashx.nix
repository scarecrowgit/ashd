{ pkgs, inputs, ... }:

# FlClashX enables TUN only when <exe dir>/FlClashCore is root-owned and setuid
# (it stat()s the file), so run it from a copy outside the read-only store:
# real FlClashX + setuid FlClashCore, lib/ and data/ linked back to the store.
# Refreshed on activation whenever the package changes.
let
  flclashx = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.flclashx;
in
{
  environment.systemPackages = [ flclashx ];

  # TUN replies (e.g. hijacked DNS from the LAN router) arrive on the tun device
  # while the route back to their source is via the physical NIC; strict rpfilter
  # drops them and nothing resolves
  networking.firewall.checkReversePath = "loose";

  system.activationScripts.flclashx = ''
    src=${flclashx}/opt/FlClashX
    dst=${flclashx.tunDir}
    if [ "$(cat "$dst/.source" 2>/dev/null)" != "$src" ]; then
      rm -rf "$dst.new"
      mkdir -p "$dst.new"
      cp "$src/FlClashX" "$dst.new/"
      install -m 4755 "$src/FlClashCore" "$dst.new/"
      ln -s "$src/lib" "$src/data" "$dst.new/"
      echo "$src" > "$dst.new/.source"
      rm -rf "$dst"
      mv "$dst.new" "$dst"
    fi
  '';
}
