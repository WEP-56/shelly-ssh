{ pkgs ? import <nixpkgs> {} }:
# comment
let
  name = "world ${pkgs.lib.version}";
  script = ''
    echo ''${var} ${name}
  '';
in pkgs.mkShell { buildInputs = [ ./path/to ]; }
