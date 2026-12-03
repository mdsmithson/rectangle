"""Validate requested TCP ports against saved profiles, live Docker bindings, and host sockets."""
import errno
import ipaddress
import json
from pathlib import Path
import re
import socket
import subprocess
import sys

MAX_PORTS = 16
IDENTITY = re.compile(r"[0-9a-f]{32}")


def parse(value):
    if value == "-":
        return []
    fields = value.split(",")
    if len(fields) > MAX_PORTS:
        raise ValueError(f"Publish at most {MAX_PORTS} TCP ports per tab.")
    if any(not re.fullmatch(r"[1-9][0-9]{3,4}", field) for field in fields):
        raise ValueError("Enter TCP ports from 1024 to 65535.")
    ports = [int(field) for field in fields]
    if any(not 1024 <= port <= 65535 for port in ports):
        raise ValueError("Enter TCP ports from 1024 to 65535.")
    if len(set(ports)) != len(ports):
        raise ValueError("Each TCP port can only be assigned once per tab.")
    return ports


def saved_ports(saved, own):
    for profile in saved.iterdir():
        if profile.name == own or not IDENTITY.fullmatch(profile.name) or not profile.is_file():
            continue
        fields = profile.read_text().split()
        if len(fields) == 2 and fields[1].startswith("agent:"):
            parts = fields[1].split(":")
            if len(parts) >= 3:
                yield from parse(parts[2])


def docker_ports(own):
    ids = subprocess.check_output(["docker", "ps", "-q"], text=True, timeout=8).split()
    used, retained = set(), set()
    for offset in range(0, len(ids), 200):
        records = subprocess.check_output(
            ["docker", "inspect", "-f",
             '[{{json .HostConfig.PortBindings}},{{json .NetworkSettings.Ports}},{{json .Config.Labels}}]',
             *ids[offset:offset + 200]], text=True, timeout=8)
        for record in records.splitlines():
            planned, active, labels = json.loads(record)
            ports = {
                int(item["HostPort"])
                for bindings in (planned, active)
                for protocol, publications in (bindings or {}).items()
                if protocol.endswith("/tcp")
                for item in publications or []
                if item.get("HostPort", "").isdigit()
            }
            if own and (labels or {}).get("rectangle.profile") == own:
                retained.update(ports)
            else:
                used.update(ports)
    return used, retained


def available(port):
    families = [(socket.AF_INET, "0.0.0.0")]
    if socket.has_ipv6:
        families.append((socket.AF_INET6, "::"))
    for family, interface in families:
        try:
            with socket.socket(family) as probe:
                if family == socket.AF_INET6:
                    probe.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
                probe.bind((interface, port))
        except OSError as error:
            if family == socket.AF_INET6 and error.errno in (errno.EAFNOSUPPORT, errno.EPROTONOSUPPORT, errno.EADDRNOTAVAIL):
                continue
            if error.errno in (errno.EADDRINUSE, errno.EACCES):
                return False
            raise
    return True


def main(operation, saved, value, own="", bind_ip="127.0.0.1"):
    ports = parse(value)
    if operation == "parse":
        print(" ".join(map(str, ports)))
        return
    if operation != "suggest" and not ports:
        return
    address = ipaddress.IPv4Address(bind_ip)
    if address.is_unspecified or address.is_multicast:
        raise ValueError("Invalid Agent bind address on this host.")
    with socket.socket() as probe:
        probe.bind((str(address), 0))
    reserved = set(saved_ports(Path(saved), own))
    used, retained = docker_ports(own if operation == "edit" else "")
    if operation == "suggest":
        excluded = reserved | used | set(ports)
        for port in range(4000, 65536):
            if port not in excluded and available(port):
                print(f"RECTAGENTPORT1 {port}")
                return
        raise ValueError("No free Agent TCP port was found from 4000 to 65535.")
    for port in ports:
        if port in reserved:
            raise ValueError(f"Port {port} is already assigned to another saved tab.")
        if port in used or (port not in retained and not available(port)):
            raise ValueError(f"Port {port} is already in use on this host. Choose a different port.")


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
