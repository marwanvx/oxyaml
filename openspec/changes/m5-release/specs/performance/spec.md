## Purpose
Guaranteeing the speed and memory advantages that are the reason to switch from yaml-language-server.

## ADDED Requirements

### Requirement: Latency budgets
A release build SHALL meet the latency budgets in docs/PLAN.md on the bench inputs, and CI SHALL fail when a budget is missed.

#### Scenario: Edit on big file
- **WHEN** an edit is made in bench big.yaml with the schema cached
- **THEN** diagnostics arrive within 150 ms

#### Scenario: Startup
- **WHEN** the binary is started
- **THEN** the initialize response arrives within 10 ms

### Requirement: Memory budgets
A release build SHALL stay within 20 MB peak RSS on bench small and 150 MB on bench big.

#### Scenario: Big file memory
- **WHEN** bench big.yaml is opened and edited 10 times
- **THEN** peak RSS stays at or below 150 MB

