---
name: read-chart
description: Draw a candlestick chart from prices/ and read its trend, momentum, volume, and levels.
---

# Read a Chart

1. Get the prices with the get-data skill.
2. With Python, draw daily candlesticks with volume below, and the 50-
   and 200-day moving averages. Save it beside the report.
3. Compute and report:
   - the trend: price against each moving average, and their slopes;
   - momentum: the 14-day RSI and the MACD, and where each crossed last;
   - volume: today's against its 50-day average;
   - support and resistance: the levels price turned at more than once;
   - the largest fall from a high in the period.
4. Name any pattern only when the chart shows it clearly, and say how
   often such a pattern fails.
5. Write `reports/<date>-<symbol>-chart.md`: what the chart shows, then
   what it can't say.
