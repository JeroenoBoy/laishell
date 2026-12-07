{ self }:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.vim-shell;
  yamlFormat = pkgs.formats.yaml { };
in
{
  options.programs.vim-shell = {
    enable = lib.mkEnableOption "vim-shell, an extensible Vim-keybind desktop shell for Hyprland";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "vim-shell.packages.\${pkgs.stdenv.hostPlatform.system}.default";
      description = "The vim-shell package to install.";
    };

    autostart = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Whether to start the vim-shell daemon automatically with Hyprland via a systemd user service.";
    };

    settings = lib.mkOption {
      type = yamlFormat.type;
      default = { };
      description = ''
        Configuration written as portable YAML to `~/.config/vim-shell/config.yaml`.
        Because the binary reads standard YAML, the generated file can also be copied
        directly to any non-NixOS Linux system.
      '';
      example = lib.literalExpression ''
        {
          theme = "laios";
          terminal = "kitty";
          vim = {
            default_view = "apps";
            apps_grid = true;
            app_grid_columns = 8;
          };
          bar = {
            enabled = true;
            position = "top";
            height = 20;
            floating_islands = true;
            left = [ "battery" "memory" "cpu" "storage" "temp" ];
            center = [ "workspaces" ];
            right = [ "audio" "network" "bluetooth" "clock" "mode_indicator" ];
          };
          wallpaper = {
            directories = [ "~/Documents/Wallpapers" ];
            animation_mode = "auto";
          };
          custom_modules = [
            {
              id = "scripts";
              name = "Quick Scripts";
              key = "r";
              icon = "󰯂";
              items = [
                { id = "reload-hypr"; title = "Reload Hyprland"; exec = "hyprctl reload"; }
              ];
            }
          ];
        }
      '';
    };

    extraCss = lib.mkOption {
      type = lib.types.lines;
      default = "";
      description = "Additional GTK4 CSS appended to ~/.config/vim-shell/custom.css after the active theme.";
    };
  };

  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];

    xdg.configFile."vim-shell/config.yaml" = lib.mkIf (cfg.settings != { }) {
      source = yamlFormat.generate "vim-shell-config.yaml" cfg.settings;
    };

    xdg.configFile."vim-shell/custom.css" = lib.mkIf (cfg.extraCss != "") {
      text = cfg.extraCss;
    };

    systemd.user.services.vim-shell = lib.mkIf cfg.autostart {
      Unit = {
        Description = "vim-shell daemon (Hyprland top bar & Vim command overlay)";
        PartOf = [ "graphical-session.target" ];
        After = [ "graphical-session.target" ];
        ConditionEnvironment = "HYPRLAND_INSTANCE_SIGNATURE";
      };
      Service = {
        ExecStart = "${lib.getExe cfg.package} daemon";
        Restart = "on-failure";
        RestartSec = 2;
      };
      Install = {
        WantedBy = [ "graphical-session.target" ];
      };
    };
  };
}
