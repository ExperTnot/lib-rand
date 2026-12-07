import logging
import os
import secrets
from dataclasses import dataclass
from pathlib import Path

logger = logging.getLogger(__name__)

MIN_SECRET_LEN = 32


@dataclass(frozen=True)
class WebConfig:
    config_dir: Path
    media_root: Path
    password: str
    secret: str
    host: str = "0.0.0.0"
    port: int = 8765

    @property
    def auth_required(self):
        return bool(self.password)

    @property
    def cache_dir(self):
        return self.config_dir / "cache"


def _load_secret(config_dir):
    """A per-install signing key, created on first start and kept in the config folder."""
    path = config_dir / "secret.key"
    try:
        value = path.read_text(encoding="ascii").strip()
        if len(value) >= MIN_SECRET_LEN:
            return value
    except FileNotFoundError:
        pass
    except OSError:
        logger.warning("Could not read %s, generating a new key", path, exc_info=True)
    value = secrets.token_hex(32)
    try:
        path.write_text(value, encoding="ascii")
        path.chmod(0o600)
    except OSError:
        logger.warning("Could not store %s; sessions end on restart", path, exc_info=True)
    return value


def from_env(**overrides):
    """Build the config from LIBRAND_* environment variables (overrides win)."""
    env = os.environ
    config_dir = Path(overrides.get("config_dir") or env.get("LIBRAND_CONFIG", "/config"))
    media_root = Path(overrides.get("media_root") or env.get("LIBRAND_MEDIA_ROOT", "/media"))
    config_dir.mkdir(parents=True, exist_ok=True)
    password = overrides.get("password")
    if password is None:
        password = env.get("LIBRAND_PASSWORD", "")
    secret = overrides.get("secret") or env.get("LIBRAND_SECRET") or _load_secret(config_dir)
    return WebConfig(
        config_dir=config_dir,
        media_root=media_root,
        password=password,
        secret=secret,
        host=overrides.get("host") or env.get("LIBRAND_HOST", "0.0.0.0"),
        port=int(overrides.get("port") or env.get("LIBRAND_PORT", "8765")),
    )
