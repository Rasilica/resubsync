#!/bin/sh
# Prints the licenses of the crates in a directory made by `cargo vendor`.
set -e
for crate in "$1"/*/; do
  printf '\n======== %s\n' "$(basename "$crate")"
  awk '/^\[/ { package = /^\[package\]/ } package && /^(version|license|repository) = /' "$crate/Cargo.toml"
  find "$crate" -maxdepth 1 -type f \( -iname 'licen[cs]e*' -o -iname 'notice*' \) -exec cat {} +
done
