"""Sends command lines to a vinput.py listening socket and waits for each "done".
usage: vclick.py SOCKET "move 10 20" "down" ..."""
import socket
import sys

s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
f = s.makefile("rw")
for line in sys.argv[2:]:
    f.write(line + "\n")
    f.flush()
    f.readline()
