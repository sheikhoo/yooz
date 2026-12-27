# Malformed WAR fixtures

These archives are invalid on purpose. Generate them with:

``` text
powershell -File scripts/build-malformed-war-fixtures.ps1
```

They exist so later extraction tests can prove rejection of non-ZIP
files, zip-slip entries, missing `WEB-INF`, and absolute archive paths.
YOOZ does not deploy them in Phase 8.
