"""Masks per-request values in a `curl -D - -o -` dump (see parity.sh)."""
import re
import sys



def normalize(raw: bytes) -> bytes:
    head, _, body = raw.partition(b"\r\n\r\n")
    return _normalize(head, body)


def _normalize(head: bytes, body: bytes) -> bytes:
    lines = head.decode("latin-1").split("\r\n")
    status = lines[0].split(" ")[1] if lines and lines[0] else "none"
    skip = {"date", "server", "connection", "transfer-encoding", "content-length", "keep-alive", "x-powered-by", "etag", "x-cimaise-cache"}
    headers = []
    for line in lines[1:]:
        name, _, value = line.partition(":")
        name, value = name.strip().lower(), value.strip()
        if name in skip:
            continue
        if name == "expires" and value != "0":
            value = "DATE"
        if name == "set-cookie":
            value = re.sub(r"=[0-9a-f]{26,64}", "=ID", value)
            value = re.sub(r"=1(?:%7C|\|)\d+(?:%7C|\|)[0-9a-f]{64}", "=CONSENT", value)
            value = re.sub(r"expires=[^;]*", "expires=DATE", value)
            value = re.sub(r"Max-Age=\d+", "Max-Age=N", value)
        if name == "x-csrf-token":
            value = "TOKEN"
        if name == "content-security-policy":
            value = re.sub(r"'nonce-[^']*'", "'nonce-N'", value)
        headers.append(f"{name}: {value}")
    out = f"status {status}\n" + "\n".join(sorted(headers)) + "\n\n"
    text = body.decode("utf-8", "surrogateescape")
    text = re.sub(r'nonce(-|=")[A-Za-z0-9+/=]{24}', r"nonce\1N", text)
    text = re.sub(r"cspNonce = '[^']*'", "cspNonce = 'N'", text)
    text = re.sub(r'name="csrf" value="[0-9a-f]{64}"', 'name="csrf" value=""', text)
    text = re.sub(r"\b[0-9a-f]{64}\b", "HEX64", text)
    return out.encode() + text.encode("utf-8", "surrogateescape")


if __name__ == "__main__":
    sys.stdout.buffer.write(normalize(sys.stdin.buffer.read()))
