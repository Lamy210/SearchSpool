## ADDED Requirements

### Requirement: Reliability measurement recording
The project SHALL record reliability measurement runs (load, soak, binary smoke,
SBOM, competitor baseline) in `docs/benchmark.md` with honest framing of
conditions, failures counted, and unverified gates explicitly labelled.

#### Scenario: Measurement run recorded after release-gate work
Given a reliability or release-gate change has been executed
When the measurement run completes (including partial/upstream-throttled results)
Then the date, build configuration, raw numbers, failure counts, and caveats
  are appended to `docs/benchmark.md`
  And unverified formal gates remain labelled as unverified
  And no code behaviour changes are introduced by the recording itself
