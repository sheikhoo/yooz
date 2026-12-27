# Phase 10 TCK status

Date: 2026-12-24

Servlet TCK 6.1.1 was not executed.

Reasons:

- YOOZ Core still implements HTTP/1.1 only. Servlet 6.1 requires HTTP/2.
- Phase 10 adds a documented subset, not the full required container
  behavior.
- The TCK license forbids partial-compatibility claims based on TCK
  runs.
- The Phase 8 test plan says early Phase 10 uses YOOZ-owned tests only.

Result recorded in `docs/war-compatibility-matrix.md`: TCK not executed.
YOOZ does not claim Jakarta Servlet compatibility.
