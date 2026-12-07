"""Run the lib·rand web app:  python -m librand.web [--media DIR] [--config DIR] [--port N]

Settings also come from LIBRAND_MEDIA_ROOT, LIBRAND_CONFIG, LIBRAND_PORT,
LIBRAND_HOST, LIBRAND_PASSWORD and LIBRAND_LOG_LEVEL.
"""

import argparse
import logging
import os
import sys

LOG_FORMAT = "%(asctime)s %(levelname)-7s [%(threadName)s] %(name)s: %(message)s"


def main(argv=None):
    parser = argparse.ArgumentParser(prog="librand-web", description=__doc__.splitlines()[0])
    parser.add_argument("--media", help="media root folder (default /media)")
    parser.add_argument("--config", help="folder for settings, index and thumbnails")
    parser.add_argument("--host")
    parser.add_argument("--port", type=int)
    args = parser.parse_args(argv)

    level_name = os.environ.get("LIBRAND_LOG_LEVEL", "INFO").strip().upper()
    level = logging.getLevelName(level_name)
    logging.basicConfig(level=level if isinstance(level, int) else logging.INFO,
                        format=LOG_FORMAT, stream=sys.stdout)

    import uvicorn

    from .app import create_app
    from .config import from_env

    config = from_env(media_root=args.media, config_dir=args.config, host=args.host,
                      port=args.port)
    logging.getLogger(__name__).info(
        "lib·rand web on http://%s:%d (media %s, config %s, password %s)",
        config.host, config.port, config.media_root, config.config_dir,
        "on" if config.auth_required else "off",
    )
    uvicorn.run(create_app(config), host=config.host, port=config.port,
                log_level="warning", access_log=False, proxy_headers=False)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
