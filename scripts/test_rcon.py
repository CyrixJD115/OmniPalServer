"""Exercise the embedded client against a local socket pair, without a game."""
import socket
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "backend/omnipal-server/src/palworld"))
from rcon import packet, read_packet, run


class RconTest(unittest.TestCase):
    def test_packet_layout_and_multiple_frames(self):
        self.assertEqual(packet(2, 2, "abc"), b'\r\0\0\0\2\0\0\0\2\0\0\0abc\0\0')
        client, server = socket.socketpair()
        with client, server, server.makefile("rb") as stream:
            client.settimeout(1)
            server.sendall(packet(1, 0, "") + packet(1, 2, "") + packet(2, 0, "abc")
                           + packet(2, 0, " ✓") + packet(2, 0, ""))
            self.assertEqual(run(client, "pass", "version").decode(), "abc ✓")
            self.assertEqual(read_packet(stream), (1, 3, b"pass"))
            self.assertEqual(read_packet(stream), (2, 2, b"version"))

    def test_refused_grant_is_not_retried(self):
        for command in ("givepal steam_1 WeaselDragon 25", "give steam_1 PalSphere 10"):
            client, server = socket.socketpair()
            with client, server, server.makefile("rb") as stream:
                server.sendall(packet(1, 2, "") + packet(2, 0, "Unknown command") + packet(2, 0, ""))
                self.assertEqual(run(client, "pass", command), b"Unknown command")
                client.shutdown(socket.SHUT_WR)
                self.assertEqual(read_packet(stream), (1, 3, b"pass"))
                self.assertEqual(read_packet(stream), (2, 2, command.encode()))
                self.assertIsNone(read_packet(stream))

    def test_auth_rejection_never_sends_command(self):
        client, server = socket.socketpair()
        with client, server:
            server.sendall(packet(-1, 2, ""))
            with self.assertRaises(SystemExit) as error:
                run(client, "pass", "version")
            self.assertEqual(error.exception.code, 2)
            self.assertEqual(server.recv(2048), packet(1, 3, "pass"))

    def test_truncated_response_is_not_reported_as_success(self):
        client, server = socket.socketpair()
        with client, server:
            server.sendall(packet(1, 2, "") + packet(2, 0, "bad")[:-2])
            server.shutdown(socket.SHUT_WR)
            with self.assertRaises(EOFError):
                run(client, "pass", "version")


if __name__ == "__main__":
    unittest.main()
