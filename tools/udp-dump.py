#!/usr/bin/env python3
"""Dump rå UDP-datagrammer på Fujis AutoSave-porter (51541/51542).

Kjør på Mac-en mens du betjener kameraet — viser nøyaktig hva kameraet
sender og når, uten libfuji i veien. Avslutt med Ctrl-C.
"""
import socket
import datetime

PORTS = {51541: "CONNECT", 51542: "REGISTER"}

socks = []
for port, label in PORTS.items():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    try:
        s.bind(("", port))
        socks.append((s, port, label))
        print(f"lytter på udp/{port} ({label})")
    except OSError as e:
        print(f"klarte ikke å binde udp/{port}: {e}")

print("\nBetjen kameraet nå — alt kameraet sender vises her.\n")
while True:
    for s, port, label in socks:
        s.settimeout(0.5)
        try:
            data, addr = s.recvfrom(2048)
        except socket.timeout:
            continue
        ts = datetime.datetime.now().strftime("%H:%M:%S")
        print(f"[{ts}] udp/{port} ({label}) fra {addr[0]}:{addr[1]}")
        print("  " + data.decode("utf-8", "replace").replace("\r\n", " | ").strip())
        print()
