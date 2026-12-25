#!/usr/bin/env python3
"""A local page that reports every key and input event it receives.

usage: key-page.py LOG PORT_FILE

Serves the page on 127.0.0.1, writes the port it chose to PORT_FILE and appends one line per
event to LOG. The page's one text field has the focus; "ready" is logged when it does.
"""
import http.server
import sys

PAGE = b"""<!doctype html><meta charset="utf-8"><title>key page</title>
<textarea id="t" autofocus style="width:90vw;height:60vh"></textarea>
<script>
const t = document.getElementById('t');
let sent = Promise.resolve();
const report = line => { sent = sent.then(() => fetch('/', {method: 'POST', body: line})); };
for (const type of ['keydown', 'keypress', 'keyup'])
  addEventListener(type, e => report(`${type} key=${e.key} code=${e.code} keyCode=${e.keyCode}`), true);
// Code points, so that half of a surrogate pair shows as itself.
const points = s => [...(s ?? '')].map(c => c.codePointAt(0).toString(16)).join(' ');
for (const type of ['beforeinput', 'input'])
  addEventListener(type, e => report(`${type} ${e.inputType} data=[${points(e.data)}] value=[${points(t.value)}]`), true);
const ready = () => { t.focus(); if (document.hasFocus()) report('ready'); else setTimeout(ready, 100); };
ready();
</script>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)

    def do_POST(self):
        line = self.rfile.read(int(self.headers["Content-Length"])).decode()
        with open(sys.argv[1], "a", encoding="utf-8") as log:
            log.write(line.replace("\n", "\\n") + "\n")
        self.send_response(204)
        self.end_headers()

    def log_message(self, *args):
        pass


server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
with open(sys.argv[2], "w") as f:
    f.write(str(server.server_address[1]))
server.serve_forever()
