{ hostVars, pkgs, ... }:

{
  virtualisation.docker = {
    enable = true;
    daemon.settings = {
      data-root = "/mnt/storage/docker";
    };
    # Reclaim disk space automatically: stopped containers, networks, build
    # cache and every image no container uses, once older than a week.
    # Volumes are never touched (they hold data).
    autoPrune = {
      enable = true;
      dates = "weekly";
      flags = [ "--all" "--filter" "until=168h" ];
    };
  };

  users.users.${hostVars.userName}.extraGroups = [ "docker" ];

  environment.systemPackages = with pkgs; [
    docker-compose
  ];
}
