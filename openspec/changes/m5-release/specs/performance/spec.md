## Purpose
Guaranteeing the speed and memory advantages that are the reason to switch from yaml-language-server.

## ADDED Requirements

### Requirement: Latency budgets
A release build SHALL meet every latency budget in docs/PLAN.md "Performance budgets" on the bench inputs and platform stated there, and the release workflow SHALL fail when a budget is missed.

#### Scenario: Edit on big file
- **WHEN** an edit is made in bench big.yaml with the schema cached
- **THEN** diagnostics arrive within the edit → diagnostics budget for the big file

#### Scenario: Startup
- **WHEN** the binary is started
- **THEN** the initialize response arrives within the startup budget

### Requirement: Memory budgets
A release build SHALL stay within the peak RSS budgets in docs/PLAN.md on bench small and big.

#### Scenario: Big file memory
- **WHEN** bench big.yaml is opened and edited 10 times
- **THEN** peak RSS stays within the big-file memory budget
