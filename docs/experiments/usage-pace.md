# Optional usage pace indicator

The Coding Plan card can show a small, explicitly estimated pace indicator when all required Provider facts are available.

## Required data

- Exact Provider reset timestamp (`estimatedReset` must not be true).
- Provider-reported or contract-defined window duration.
- Current used percentage.
- Enough elapsed time to avoid a noisy beginning-of-window estimate.
- A healthy, current Monitor snapshot.

The UI never parses a label such as “Weekly” to invent a duration. If any input is missing, the pace indicator is omitted.

## Calculation

The simple estimate compares:

- Expected used percentage: elapsed window time / full window duration.
- Actual used percentage: Provider snapshot value.

A ±5 percentage-point band is considered near sustainable pace. A linear exhaustion time is shown only when the current average rate would reach 100% before reset.

This is a local estimate, not Provider data. It can be hidden in Settings. The preference does not alter notifications, quota values, refresh cadence, or history, and it does not perform cross-currency or cross-window prediction.
