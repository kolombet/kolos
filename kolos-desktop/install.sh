#!/bin/bash
set -e
cd "$(dirname "${BASH_SOURCE[0]}")"
sudo install -Dm755 pocknix-desktop        /usr/bin/pocknix-desktop
sudo install -Dm755 kolos-desktop-select   /usr/bin/kolos-desktop-select
echo "installed. test with: kolos-desktop-select current"
