#!/usr/bin/env python3
import pathlib

here = pathlib.Path(__file__).resolve().parent
data = (here.parent / "assets" / "Arimo.ttf").read_bytes()
body = "".join(f"\\x{byte:02x}" for byte in data)
(here / "src" / "arimo.blood").write_text(f'namespace eel\n\npub const ARIMO: [u8; {len(data)}] = b"{body}"\n')
