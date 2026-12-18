"""Post the release announcement to the mc-rs channel on Discord, through a webhook.

    python scripts/release/discord_announce.py           send the message of release_info.py discord
    python scripts/release/discord_announce.py --check   check that the webhook targets the mc-rs channel,
                                                         without sending anything
    python scripts/release/discord_announce.py --print   print the message, without contacting Discord

The webhook URL comes from the MCRS_DISCORD_WEBHOOK environment variable (a GitHub secret in the release
workflow); it is never printed. Called by the `announce` job of .github/workflows/release.yml.
"""

import json
import os
import re
import sys
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

import release_info

# 🦀・mc-rs, in the ⛏️ MINECRAFT category of the Ascencia server.
DEVLOG_CHANNEL_ID = "1519826204725739531"
WEBHOOK_PATTERN = r"https://discord\.com/api/v10/webhooks/\d+/[\w-]+"
# flags 4: no link preview, as in the channel's other messages.
SUPPRESS_EMBEDS = 4


def discord(request: Request) -> dict:
    request.add_header("User-Agent", "DiscordBot (https://github.com/pedrokarim/mc-rs, 1.0)")
    try:
        with urlopen(request, timeout=20) as response:
            return json.load(response)
    except HTTPError as error:
        try:
            code = json.load(error).get("code")
        except (ValueError, AttributeError):
            code = None
        detail = f" (Discord code {code})" if isinstance(code, int) else ""
        sys.exit(f"Discord answered HTTP {error.code}{detail}.")
    except (URLError, TimeoutError):
        sys.exit("Discord cannot be reached.")


def webhook_url() -> str:
    url = os.environ.get("MCRS_DISCORD_WEBHOOK", "")
    if not re.fullmatch(WEBHOOK_PATTERN, url):
        sys.exit("MCRS_DISCORD_WEBHOOK is missing or is not a Discord webhook URL.")
    return url


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    mode = sys.argv[1] if len(sys.argv) > 1 else ""
    if mode == "--print":
        print(release_info.discord_message())
        return
    url = webhook_url()
    if mode == "--check":
        info = discord(Request(url))
        if info.get("channel_id") != DEVLOG_CHANNEL_ID:
            sys.exit("The webhook targets another channel.")
        print("Webhook checked: it targets the mc-rs channel. Nothing sent.")
        return
    if mode:
        sys.exit(__doc__)
    payload = {
        "content": release_info.discord_message(),
        "allowed_mentions": {"parse": []},
        "flags": SUPPRESS_EMBEDS,
    }
    request = Request(
        url + "?wait=true",
        data=json.dumps(payload).encode(),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    posted = discord(request)
    if posted.get("channel_id") != DEVLOG_CHANNEL_ID:
        sys.exit("The announcement was sent, but Discord reports an unexpected channel.")
    print("Announcement sent to the mc-rs channel.")


if __name__ == "__main__":
    main()
