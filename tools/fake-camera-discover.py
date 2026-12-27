#!/usr/bin/env python3
"""Syntetisk 'kamera' for lokal ende-til-ende-test av sync-flyten.

Sender DISCOVER-datagrammer til 127.0.0.1:51541 (som vcam gjør mot
ekte nett) — brukes sammen med `fujicli autosave` mot en vcam-instans.
"""
import socket
import time
import sys

msg = (
    "DISCOVER fujicli HTTP/1.1\r\n"
    "MX:3\r\n"
    "HOST:127.0.0.255:|\r\n"
    "DSCADDR:127.0.0.1\r\n"
    "SERVICE:PCAUTOSAVE/1.0\r\n"
)

s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
deadline = time.time() + int(sys.argv[1]) if len(sys.argv) > 1 else time.time() + 60
while time.time() < deadline:
    s.sendto(msg.encode(), ("127.0.0.1", 51541))
    print("DISCOVER sendt")
    time.sleep(2)
print("ferdig")
