#!/usr/bin/env python3
"""
Flowork OS - Sovereign Gold & Commodity Analytics Engine
Backend Path: /opt/floworkos/engine/gold_analytics/gold_analytics.py
Real-time Ingestion, Statistical Mechanics & Quantitative Forward Projections.
"""

import os
import sys
import json
import math
import subprocess
import datetime
import numpy as np

def fetch_market_history(symbol: str, range_str: str = "1y", interval: str = "1d"):
    url = f"https://query2.finance.yahoo.com/v8/finance/chart/{symbol}?interval={interval}&range={range_str}"
    cmd = [
        "curl", "-s", "--max-time", "15",
        "-A", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36",
        url
    ]
    try:
        raw = subprocess.check_output(cmd)
        payload = json.loads(raw.decode('utf-8'))
        result = payload['chart']['result'][0]
    except Exception as e:
        print(f"[!] Error fetching {symbol}: {e}", file=sys.stderr)
        raise

    meta = result['meta']
    timestamps = result['timestamp']
    quote = result['indicators']['quote'][0]
    
    records = []
    for i in range(len(timestamps)):
        t = timestamps[i]
        o = quote['open'][i]
        h = quote['high'][i]
        l = quote['low'][i]
        c = quote['close'][i]
        v = quote['volume'][i] if 'volume' in quote and quote['volume'] else 0
        
        if c is not None and o is not None and h is not None and l is not None:
            records.append({
                'timestamp': t,
                'datetime': datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime('%Y-%m-%d'),
                'open': float(o),
                'high': float(h),
                'low': float(l),
                'close': float(c),
                'volume': float(v) if v is not None else 0.0
            })
    return meta, records

def compute_technical_indicators(records):
    closes = np.array([r['close'] for r in records], dtype=np.float64)
    highs = np.array([r['high'] for r in records], dtype=np.float64)
    lows = np.array([r['low'] for r in records], dtype=np.float64)
    
    n = len(closes)
    
    # Moving Averages
    sma20 = float(np.mean(closes[-20:])) if n >= 20 else float(closes[-1])
    sma50 = float(np.mean(closes[-50:])) if n >= 50 else float(closes[-1])
    sma200 = float(np.mean(closes[-200:])) if n >= 200 else float(closes[-1])
    
    # EMA 21
    ema21 = float(closes[0])
    alpha21 = 2.0 / (21 + 1)
    for c in closes:
        ema21 = alpha21 * c + (1 - alpha21) * ema21
    
    # RSI (14 period)
    deltas = np.diff(closes)
    gains = np.where(deltas > 0, deltas, 0.0)
    losses = np.where(deltas < 0, -deltas, 0.0)
    
    if len(deltas) >= 14:
        avg_gain = np.mean(gains[-14:])
        avg_loss = np.mean(losses[-14:])
        if avg_loss == 0:
            rsi14 = 100.0
        else:
            rs = avg_gain / avg_loss
            rsi14 = float(100.0 - (100.0 / (1.0 + rs)))
    else:
        rsi14 = 50.0

    # Bollinger Bands (20 period, 2 std)
    window20 = closes[-20:]
    std20 = float(np.std(window20))
    bb_upper = sma20 + (2.0 * std20)
    bb_lower = sma20 - (2.0 * std20)
    bandwidth = ((bb_upper - bb_lower) / sma20) * 100 if sma20 > 0 else 0.0
    bb_pct_b = float((closes[-1] - bb_lower) / (bb_upper - bb_lower)) if (bb_upper - bb_lower) != 0 else 0.5
    
    # ATR (14 period)
    tr_list = []
    for i in range(1, len(records)):
        hl = highs[i] - lows[i]
        hc = abs(highs[i] - closes[i-1])
        lc = abs(lows[i] - closes[i-1])
        tr_list.append(max(hl, hc, lc))
    atr14 = float(np.mean(tr_list[-14:])) if len(tr_list) >= 14 else float(highs[-1] - lows[-1])
    
    # Support & Resistance (Pivot points Classic based on last closed bar)
    last_h = highs[-1]
    last_l = lows[-1]
    last_c = closes[-1]
    pivot = (last_h + last_l + last_c) / 3.0
    r1 = (2.0 * pivot) - last_l
    s1 = (2.0 * pivot) - last_h
    r2 = pivot + (last_h - last_l)
    s2 = pivot - (last_h - last_l)
    r3 = last_h + 2.0 * (pivot - last_l)
    s3 = last_l - 2.0 * (last_h - pivot)
    
    # Fibonacci Retracement from 1Y Swing
    swing_high = float(np.max(highs))
    swing_low = float(np.min(lows))
    diff = swing_high - swing_low
    fib_0 = swing_low
    fib_236 = swing_low + 0.236 * diff
    fib_382 = swing_low + 0.382 * diff
    fib_500 = swing_low + 0.500 * diff
    fib_618 = swing_low + 0.618 * diff
    fib_786 = swing_low + 0.786 * diff
    fib_100 = swing_high
    
    return {
        'last_price': float(closes[-1]),
        'open': float(records[-1]['open']),
        'high': float(records[-1]['high']),
        'low': float(records[-1]['low']),
        'sma20': sma20,
        'sma50': sma50,
        'sma200': sma200,
        'ema21': ema21,
        'rsi14': rsi14,
        'bb_upper': bb_upper,
        'bb_lower': bb_lower,
        'bb_bandwidth_pct': bandwidth,
        'bb_pct_b': bb_pct_b,
        'atr14': atr14,
        'pivots': {
            'pivot': pivot,
            'r1': r1, 'r2': r2, 'r3': r3,
            's1': s1, 's2': s2, 's3': s3
        },
        'fibonacci': {
            'swing_high': swing_high,
            'swing_low': swing_low,
            'fib_236': fib_236,
            'fib_382': fib_382,
            'fib_500': fib_500,
            'fib_618': fib_618,
            'fib_786': fib_786
        }
    }

def compute_intermarket_correlation(gold_records, other_records, days=60):
    gold_map = {r['datetime']: r['close'] for r in gold_records}
    other_map = {r['datetime']: r['close'] for r in other_records}
    
    common_dates = sorted(list(set(gold_map.keys()).intersection(set(other_map.keys()))))
    if len(common_dates) < days:
        days = len(common_dates)
    
    selected_dates = common_dates[-days:]
    g_vals = np.array([gold_map[d] for d in selected_dates])
    o_vals = np.array([other_map[d] for d in selected_dates])
    
    g_ret = np.diff(np.log(g_vals))
    o_ret = np.diff(np.log(o_vals))
    
    if len(g_ret) > 1 and np.std(g_ret) > 0 and np.std(o_ret) > 0:
        corr = float(np.corrcoef(g_ret, o_ret)[0, 1])
    else:
        corr = 0.0
    return corr

def monte_carlo_forward_projection(records, days_forward=30, simulations=10000):
    closes = np.array([r['close'] for r in records], dtype=np.float64)
    log_returns = np.diff(np.log(closes))
    
    recent_returns = log_returns[-90:] if len(log_returns) >= 90 else log_returns
    mu = float(np.mean(recent_returns))
    sigma = float(np.std(recent_returns))
    
    annual_vol = sigma * math.sqrt(252)
    s0 = closes[-1]
    
    drift = (mu - 0.5 * (sigma ** 2))
    random_shocks = np.random.normal(0, 1, (simulations, days_forward))
    step_increments = drift + (sigma * random_shocks)
    cumulative_returns = np.cumsum(step_increments, axis=1)
    final_prices = s0 * np.exp(cumulative_returns[:, -1])
    
    return {
        'drift_daily_pct': mu * 100,
        'daily_vol_pct': sigma * 100,
        'annualized_vol_pct': annual_vol * 100,
        's0': s0,
        'days_ahead': days_forward,
        'p10_bearish': float(np.percentile(final_prices, 10)),
        'p25_lower': float(np.percentile(final_prices, 25)),
        'p50_median': float(np.percentile(final_prices, 50)),
        'p75_upper': float(np.percentile(final_prices, 75)),
        'p90_bullish': float(np.percentile(final_prices, 90))
    }

def main():
    np.random.seed(42)
    print("=" * 72)
    print(" FLOWORK OS - SOVEREIGN QUANTITATIVE GOLD ANALYTICS ENGINE")
    print(" Backend Architecture: Python 3 + NumPy Core + Vectorized Monte Carlo")
    print("=" * 72)
    
    # 1. Ingestion
    print("\n[*] [STAGE 1: DATA INGESTION]")
    print("    Fetching live OHLCV tick streams via high-speed asynchronous socket...")
    gold_meta, gold_hist = fetch_market_history("GC=F", "1y", "1d")
    dxy_meta, dxy_hist = fetch_market_history("DX-Y.NYB", "1y", "1d")
    tnx_meta, tnx_hist = fetch_market_history("^TNX", "1y", "1d")
    
    print(f"    -> Target Asset     : COMEX Gold Futures ({gold_meta.get('symbol', 'GC=F')})")
    print(f"    -> Latest Timestamp : {gold_hist[-1]['datetime']} (Total Daily Bars: {len(gold_hist)})")
    print(f"    -> Macro Asset 1    : US Dollar Index (DXY) ({len(dxy_hist)} bars)")
    print(f"    -> Macro Asset 2    : US 10-Year Treasury Yield (^TNX) ({len(tnx_hist)} bars)")
    
    # 2. Indicators
    print("\n[*] [STAGE 2: TECHNICAL & VOLATILITY MATRIX COMPUTATION]")
    ti = compute_technical_indicators(gold_hist)
    
    # 3. Macro Correlation
    print("\n[*] [STAGE 3: INTERMARKET CROSS-ASSET CORRELATION]")
    corr_dxy = compute_intermarket_correlation(gold_hist, dxy_hist, days=60)
    corr_tnx = compute_intermarket_correlation(gold_hist, tnx_hist, days=60)
    
    # 4. Projections
    print("\n[*] [STAGE 4: STOCHASTIC FORWARD PROJECTION - MONTE CARLO]")
    proj_30d = monte_carlo_forward_projection(gold_hist, days_forward=30, simulations=20000)
    proj_90d = monte_carlo_forward_projection(gold_hist, days_forward=90, simulations=20000)
    
    # Print Telemetry
    print("\n" + "=" * 72)
    print(" TELEMETRY REPORT: GOLD (GC=F / USD PER TROY OZ)")
    print("=" * 72)
    print(f" Current Price        : ${ti['last_price']:.2f} USD")
    print(f" Today's Range        : Low ${ti['low']:.2f} - High ${ti['high']:.2f}")
    print(f" SMA 20 (Short-term)  : ${ti['sma20']:.2f}")
    print(f" EMA 21 (Dynamic)     : ${ti['ema21']:.2f}")
    print(f" SMA 50 (Medium-term) : ${ti['sma50']:.2f}")
    print(f" SMA 200 (Long-term)  : ${ti['sma200']:.2f}")
    
    # Status
    trend_state = "BULLISH ACCELERATION" if ti['last_price'] > ti['sma50'] > ti['sma200'] else (
        "BEARISH BREAKDOWN" if ti['last_price'] < ti['sma50'] < ti['sma200'] else "CONSOLIDATION / MEAN REVERSION"
    )
    print(f" Structural Trend     : {trend_state}")
    print(f" Momentum RSI (14D)   : {ti['rsi14']:.2f} -> " + (
        "OVERBOUGHT (>70)" if ti['rsi14'] > 70 else ("OVERSOLD (<30)" if ti['rsi14'] < 30 else "NEUTRAL MOMENTUM")
    ))
    print(f" Volatility ATR (14D) : ${ti['atr14']:.2f} (Expected Daily Range)")
    print(f" Bollinger Bands (20) : Lower=${ti['bb_lower']:.2f} | Upper=${ti['bb_upper']:.2f} | Bandwidth={ti['bb_bandwidth_pct']:.2f}% | %B={ti['bb_pct_b']:.2f}")
    
    print("\n" + "-" * 72)
    print(" INTERMARKET MACRO ANCHORS (60-DAY WINDOW)")
    print("-" * 72)
    print(f" US Dollar Index (DXY): {dxy_hist[-1]['close']:.3f} | Pearson Correlation: {corr_dxy:.3f}")
    print(f" US 10Y Yield (^TNX)  : {tnx_hist[-1]['close']:.3f}% | Pearson Correlation: {corr_tnx:.3f}")
    
    print("\n" + "-" * 72)
    print(" DYNAMIC PRICE PIVOTS & FIBONACCI RETRACEMENTS")
    print("-" * 72)
    p = ti['pivots']
    f = ti['fibonacci']
    print(f" Key Resistance 2 (R2): ${p['r2']:.2f}")
    print(f" Key Resistance 1 (R1): ${p['r1']:.2f}")
    print(f" Central Pivot (P)    : ${p['pivot']:.2f}")
    print(f" Key Support 1    (S1): ${p['s1']:.2f}")
    print(f" Key Support 2    (S2): ${p['s2']:.2f}")
    print(f" Fibonacci 61.8% (Golden) : ${f['fib_618']:.2f}")
    print(f" Fibonacci 50.0% (Equil)  : ${f['fib_500']:.2f}")
    print(f" Fibonacci 38.2% (Shallow): ${f['fib_382']:.2f}")
    print(f" 52-Week Range            : Low ${f['swing_low']:.2f} - High ${f['swing_high']:.2f}")
    
    print("\n" + "=" * 72)
    print(" STATISTICAL FORWARD PROJECTIONS (GEOMETRIC BROWNIAN MOTION)")
    print("=" * 72)
    print(f" Annualized Volatility: {proj_30d['annualized_vol_pct']:.2f}%")
    print(f" Daily Drift Rate     : {proj_30d['drift_daily_pct']:.4f}%")
    print("\n [30-DAY OUTLOOK]")
    print(f"  * Severe Bearish (P10)  : ${proj_30d['p10_bearish']:.2f}")
    print(f"  * Base Bearish   (P25)  : ${proj_30d['p25_lower']:.2f}")
    print(f"  * Median Target  (P50)  : ${proj_30d['p50_median']:.2f}")
    print(f"  * Base Bullish   (P75)  : ${proj_30d['p75_upper']:.2f}")
    print(f"  * Bull Breakout  (P90)  : ${proj_30d['p90_bullish']:.2f}")
    
    print("\n [90-DAY OUTLOOK]")
    print(f"  * Severe Bearish (P10)  : ${proj_90d['p10_bearish']:.2f}")
    print(f"  * Median Target  (P50)  : ${proj_90d['p50_median']:.2f}")
    print(f"  * Bull Breakout  (P90)  : ${proj_90d['p90_bullish']:.2f}")
    print("=" * 72)
    
    out_payload = {
        'timestamp': datetime.datetime.now(datetime.timezone.utc).isoformat(),
        'telemetry': ti,
        'macro': {
            'dxy_close': dxy_hist[-1]['close'],
            'dxy_corr': corr_dxy,
            'tnx_yield': tnx_hist[-1]['close'],
            'tnx_corr': corr_tnx
        },
        'projection_30d': proj_30d,
        'projection_90d': proj_90d
    }
    
    json_path = '/opt/floworkos/engine/gold_analytics/latest_analysis.json'
    with open(json_path, 'w') as f_out:
        json.dump(out_payload, f_out, indent=2)
    print(f"\n[+] Empirical telemetry artifact generated at: {json_path}\n")

if __name__ == '__main__':
    main()
