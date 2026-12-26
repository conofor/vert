#!/usr/bin/env python3
"""Points the catalog of language packs at a release.

    python3 -I tools/release_catalog.py dist/index.json <address of the release>

Writes the catalog to standard output with the address of every archive made
of the address of the release and the name of the file:

    https://github.com/NAME/vert/releases/download/packs-v1/en-ru-1.0.0.zip

Sizes and checksums stay as they are: the archives are the files they
describe. `dist/index.json` names each archive by its file name, and this is
what the release workflow runs before it publishes the catalog.
"""
from __future__ import annotations

import json
import sys


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(__doc__.strip())
        return 2
    catalog_path, base = argv[1], argv[2].rstrip("/")
    sys.stdout.reconfigure(encoding="utf-8")
    with open(catalog_path, encoding="utf-8") as source:
        catalog = json.load(source)
    if not base.startswith(("https://", "http://")):
        print(f"release_catalog: the address of the release must be http(s): {base}", file=sys.stderr)
        return 1
    for pack in catalog["packs"]:
        name = pack["url"].rstrip("/").rsplit("/", 1)[-1]
        if not name:
            print(f"release_catalog: the pack {pack.get('id')} names no file", file=sys.stderr)
            return 1
        pack["url"] = f"{base}/{name}"
    json.dump(catalog, sys.stdout, indent=2, ensure_ascii=False)
    print()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
