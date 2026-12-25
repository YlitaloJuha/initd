# Ads and trackers

`domains.txt` comes from [EasyList and EasyPrivacy](https://easylist.to/) by the EasyList authors, under [Creative Commons Attribution-ShareAlike 3.0](../../licenses/EasyList.txt). initd blocks requests to these domains when [another site's page](../../docs/manual/workspace.md#ads-and-trackers) makes them.

The file is a changed copy and stays under the same license. It keeps only the rules for whole domains, with or without `$third-party`, and the exceptions for whole domains, which start with `@`. A few rules that name scripts and data, such as the one for `google-analytics.com`, count as whole domains too. Rules for single paths, pages or other file types and rules that hide parts of a page are left out. Its first lines name the dates of both lists.

Run `python3 scripts/update-blocklist.py` before a release to fetch the current lists. It stops if a list names another license. Review the diff, then run `python3 scripts/release-notices.py`. The app never fetches the lists itself.
