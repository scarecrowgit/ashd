{ config, lib, ... }:

{
  config = lib.mkIf config.ashd.enable {
    security.rtkit.enable = true;

    # speech-dispatcher (TTS for screen readers) pulls espeak + mbrola voices,
    # ~0.7 GiB, and nothing here uses it.
    services.speechd.enable = false;

    services.pipewire = {
      enable = true;
      alsa.enable = true;
      alsa.support32Bit = true;
      pulse.enable = true;
      wireplumber.enable = true;
    };
  };
}
