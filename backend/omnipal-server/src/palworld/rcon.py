"""Single command Source RCON client. Run by docker exec with the script on stdin."""
import os
import socket
import struct
import sys


def packet(request_id, kind, body):
    data = body.encode("utf-8")
    return struct.pack("<iii", 10 + len(data), request_id, kind) + data + b"\0\0"


def read_packet(stream):
    # The length excludes its own four bytes. A buffered file handles both
    # split TCP reads and several packets arriving in one receive.
    header = stream.read(4)
    if not header:
        return None
    if len(header) != 4:
        raise EOFError
    size, = struct.unpack("<i", header)
    if not 10 <= size <= 4 * 1024 * 1024:
        raise ValueError("Invalid RCON packet size")
    body = stream.read(size)
    if len(body) != size:
        raise EOFError
    request_id, kind = struct.unpack_from("<ii", body)
    return request_id, kind, body[8:-2]


def run(sock, password, command):
    with sock.makefile("rb") as stream:
        sock.sendall(packet(1, 3, password))
        auth = read_packet(stream)
        # Some servers send an empty response-value before auth-response.
        if auth == (1, 0, b""):
            auth = read_packet(stream)
        if auth is None:
            raise EOFError
        if auth[:2] != (1, 2):
            sys.exit(2)
        sock.sendall(packet(2, 2, command))
        output = bytearray()
        while True:
            try:
                reply = read_packet(stream)
            except socket.timeout:
                if output:
                    break
                raise
            if reply is None:
                if output:
                    break
                raise EOFError
            request_id, kind, data = reply
            if request_id != 2 or kind != 0:
                raise ValueError("Unexpected RCON response")
            if not data:
                break
            output.extend(data)
            if len(output) > 4 * 1024 * 1024:
                raise ValueError("RCON response exceeds 4 MiB")
            sock.settimeout(1.5)
        return output


if __name__ == "__main__":
    try:
        connection = socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=10)
    except OSError:
        sys.exit(3)
    try:
        with connection:
            sys.stdout.buffer.write(run(connection, os.environ.get("ADMIN_PASSWORD", ""), sys.argv[2]))
    except (OSError, EOFError):
        sys.exit(4)
