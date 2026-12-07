"""Signed, expiring tokens (HMAC-SHA256) for the session cookie and player links.

The signing key mixes the install secret with the password, so changing the
password logs everyone out and invalidates old player links.
"""

import hashlib
import hmac
import time

SESSION_COOKIE = "librand_session"
SESSION_TTL_S = 30 * 24 * 3600
LINK_TTL_S = 24 * 3600


class Signer:
    def __init__(self, secret, password):
        material = f"{secret}\x00{password}".encode()
        self._key = hashlib.sha256(material).digest()
        self._password = password

    def check_password(self, attempt):
        return hmac.compare_digest(
            hashlib.sha256(attempt.encode()).digest(),
            hashlib.sha256(self._password.encode()).digest(),
        )

    def _mac(self, purpose, expires):
        msg = f"{purpose}|{expires}".encode()
        return hmac.new(self._key, msg, hashlib.sha256).hexdigest()[:40]

    def sign(self, purpose, ttl_s, now=None):
        expires = int((now or time.time()) + ttl_s)
        return f"{expires}.{self._mac(purpose, expires)}"

    def verify(self, purpose, token, now=None):
        if not token or "." not in token:
            return False
        raw_expires, mac = token.split(".", 1)
        try:
            expires = int(raw_expires)
        except ValueError:
            return False
        if expires < (now or time.time()):
            return False
        return hmac.compare_digest(mac, self._mac(purpose, expires))
