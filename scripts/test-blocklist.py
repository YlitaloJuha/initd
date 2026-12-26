"""Convert small made-up lists. Nothing is fetched and no file is written."""
import importlib.util
from pathlib import Path

spec = importlib.util.spec_from_file_location("lists", Path(__file__).with_name("update-blocklist.py"))
lists = importlib.util.module_from_spec(spec)
spec.loader.exec_module(lists)

HEAD = "[Adblock Plus 2.0]\n! Title: {}\n! Last modified: 1 Jan 2026 00:00 UTC\n" + lists.LICENCE + "\n"
ADS = """! A comment
||ads.example^
||x.ads.example^
||Third.Example^$third-party
||data.example^$script,third-party,xmlhttprequest
||bücher.example^
||9.9.9.9^
@@||good.ads.example^
@@||nothing.example^
@@||third.example^
"""
# None of these is a rule for a whole domain.
LEFT_OUT = """||path.example/ads/
||pages.example^$domain=news.example
||kind.example^$image
||window.example^$popup
||own.example^$script,xmlhttprequest,~third-party
||part.*.example^
||open.example
||-bad.example^
||tld^
||192.168.0.1^
||printer.local^
|https://start.example^
news.example##.ad
@@||half.ads.example^$script,xmlhttprequest
@@||path.ads.example/x
"""


def convert(ads=ADS + LEFT_OUT, privacy="||track.example^\n", head=HEAD):
    return lists.convert({"easylist": head.format("EasyList") + ads,
                          "easyprivacy": head.format("EasyPrivacy") + privacy})


def refuses(**changed):
    try:
        convert(**changed)
    except ValueError:
        return True
    return False


text, versions = convert()
rules = {line for line in text.splitlines() if not line.startswith("#")}
wanted = {"ads.example", "data.example", "xn--bcher-kva.example", "9.9.9.9", "track.example",
          "@good.ads.example"}
assert rules == wanted, rules ^ wanted
assert versions == ["EasyList, 1 Jan 2026 00:00 UTC", "EasyPrivacy, 1 Jan 2026 00:00 UTC"]
assert all(f"# {part}\n" in text for part in ["The EasyList authors (https://easylist.to/)", *versions])
assert refuses(head=HEAD.replace("licence.html", "other.html")), "another licence"
assert refuses(head=HEAD.replace("Title: {}", "Title: Some list")), "another list"
assert refuses(head=HEAD.replace("! Last modified", "! Seen")), "no date"
assert refuses(ads="", privacy=""), "an empty list"
notice = lists.dated("EasyList, then\nEasyPrivacy, then\n", versions)
assert notice == "\n".join(versions) + "\n", notice
bundled = lists.OUTPUT.read_text(encoding="utf-8")
for line in lists.NOTICE.read_text(encoding="utf-8").splitlines():
    if line.startswith(("EasyList, ", "EasyPrivacy, ")):
        assert f"# {line}\n" in bundled, "The notice has other dates than the list"
print("the block list script takes whole domains only")
