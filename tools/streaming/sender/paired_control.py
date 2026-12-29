"""Pinned control stream used by both desktop senders and cursor transport."""
import hashlib
import socket
import ssl


class PeerClosedDuringNegotiation(ConnectionError):
    pass


def paired_control(cfg, endpoint, request, expected, timeout, owner=None):
    """Open one pinned control channel. Never share an SSL object across threads."""
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.load_verify_locations(cafile=str(cfg / 'ca.pem'))
    ctx.load_cert_chain(certfile=str(cfg / 'host.crt'), keyfile=str(cfg / 'host.key'))
    raw = socket.create_connection(endpoint(), 1.7)
    if owner: owner.socket = raw
    secured = None
    try:
        raw.settimeout(2)
        raw.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        secured = ctx.wrap_socket(raw, server_hostname='t113-side-screen')
        if owner: owner.socket = secured
        pin = hashlib.sha256(secured.getpeercert(binary_form=True)).hexdigest()
        if pin not in (cfg / 'server.sha256').read_text().split():
            raise ssl.SSLError('配对板身份不匹配')
        secured.sendall(request)
        answer = bytearray()
        while len(answer) < len(expected):
            chunk = secured.recv(len(expected) - len(answer))
            if not chunk:
                raise PeerClosedDuringNegotiation('控制连接已关闭')
            answer.extend(chunk)
        if answer != expected:
            raise ConnectionError('控制协议不匹配')
        secured.settimeout(timeout)
        return secured
    except BaseException:
        (secured or raw).close()
        raise
