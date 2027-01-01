# Site endings

`public-suffix-list.txt` comes from the [public suffix list](https://publicsuffix.org/), under the [Mozilla Public License 2.0](../../licenses/public-suffix-list.txt). It names the endings under which every site has another owner, such as `co.uk` and `github.io`. initd uses it to tell [which addresses a password closes to agents](../../docs/manual/workspace.md#passwords-and-agents).

The file is a changed copy and stays under the same license. It keeps only the rules with more than one part, without comments, in Punycode and sorted. Its first lines name the version.

Run `python3 scripts/update-site-endings.py` before a release to fetch the current list. Review the diff, then run `python3 scripts/release-notices.py`. The app never fetches the list itself.
