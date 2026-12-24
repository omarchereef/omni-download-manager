"""A server that sends a video slowly, so a test can stop a download in the middle."""
import http.server,time,re,socketserver,sys
SIZE=60_000_000
class H(http.server.BaseHTTPRequestHandler):
    protocol_version="HTTP/1.1"
    def log_message(s,*a): pass
    def do_HEAD(s): s.go(False)
    def do_GET(s): s.go(True)
    def go(s,body):
        if s.path.startswith("/page"):
            h=b'<html><title>Slow clip</title><video src="slow.mp4"></video></html>'
            s.send_response(200); s.send_header("Content-Type","text/html"); s.send_header("Content-Length",str(len(h))); s.end_headers()
            if body: s.wfile.write(h)
            return
        m=re.match(r"bytes=(\d+)-(\d*)",s.headers.get("Range",""))
        a,b=(int(m[1]),int(m[2] or SIZE-1)) if m else (0,SIZE-1)
        s.send_response(206 if m else 200); s.send_header("Accept-Ranges","bytes"); s.send_header("ETag",'"x"')
        s.send_header("Content-Length",str(b-a+1)); s.send_header("Content-Type","video/mp4")
        if m: s.send_header("Content-Range",f"bytes {a}-{b}/{SIZE}")
        s.end_headers()
        if not body: return
        n=b-a+1
        try:
            while n>0:
                k=min(n,65536); s.wfile.write(b"\7"*k); n-=k; time.sleep(0.12)
        except OSError: pass
class S(socketserver.ThreadingMixIn,http.server.HTTPServer): daemon_threads=True
S(("127.0.0.1",8099),H).serve_forever()
