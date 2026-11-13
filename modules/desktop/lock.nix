# rice-lock authenticates through PAM service "rice-lock".
{ config, lib, ... }:

{
  config = lib.mkIf config.rice.enable {
    security.pam.services.rice-lock = { };
  };
}
