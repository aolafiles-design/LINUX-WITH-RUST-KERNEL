#!/usr/bin/env python3
"""
Flowork OS — FXCalc: Sovereign Forex Position Size & Risk Management Engine
Canonical Location: /opt/floworkos/engine/fxcalc/fxcalc.py
Based on Tyler Katz's fxcalc architecture with 100% feature parity + Flowork OS Pure Optical Crystal Glass.

Features:
- Full support for 8 Account Currencies (USD, EUR, GBP, JPY, CHF, AUD, CAD, NZD)
- Full support for 11 Leverage settings (1:1 to 3000:1)
- Full support for 21 FX Instruments (Majors, Crosses, Gold XAU/USD, Metals & Exotics)
- High Price & Low Price range calculations
- High Price, Low Price & Average Price Position Sizing (Units + Standard Lots)
- Dynamic input disabling when Base Currency == Account Currency
- Interactive Trade Details (Pip Value, Margin Used, Position Utilization %, WCMA)
- Headless CLI calculation mode (--calc)
- Native Flowork Pure Optical Crystal Glass Desktop GUI
"""

import sys
import os
import math
import json
import argparse
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Pango", "1.0")
from gi.repository import Gtk, Gdk, GLib, Pango

# ── Supported Instruments & Data (Full Upstream Parity) ──
SUPPORTED_PAIRS = [
    {"name": "EUR/USD", "base": "EUR", "quote": "USD", "default_high": 1.0580, "default_low": 1.0510},
    {"name": "GBP/USD", "base": "GBP", "quote": "USD", "default_high": 1.2650, "default_low": 1.2580},
    {"name": "USD/JPY", "base": "USD", "quote": "JPY", "default_high": 154.80, "default_low": 153.90},
    {"name": "XAU/USD", "base": "XAU", "quote": "USD", "default_high": 2695.00, "default_low": 2675.00},
    {"name": "USD/CHF", "base": "USD", "quote": "CHF", "default_high": 0.8890, "default_low": 0.8810},
    {"name": "AUD/USD", "base": "AUD", "quote": "USD", "default_high": 0.6550, "default_low": 0.6490},
    {"name": "USD/CAD", "base": "USD", "quote": "CAD", "default_high": 1.4060, "default_low": 1.3980},
    {"name": "NZD/USD", "base": "NZD", "quote": "USD", "default_high": 0.5920, "default_low": 0.5860},
    {"name": "EUR/GBP", "base": "EUR", "quote": "GBP", "default_high": 0.8390, "default_low": 0.8330},
    {"name": "EUR/JPY", "base": "EUR", "quote": "JPY", "default_high": 163.20, "default_low": 162.10},
    {"name": "GBP/JPY", "base": "GBP", "quote": "JPY", "default_high": 195.20, "default_low": 193.80},
    {"name": "AUD/JPY", "base": "AUD", "quote": "JPY", "default_high": 100.80, "default_low": 99.80},
    {"name": "EUR/CHF", "base": "EUR", "quote": "CHF", "default_high": 0.9380, "default_low": 0.9310},
    {"name": "GBP/CHF", "base": "GBP", "quote": "CHF", "default_high": 1.1220, "default_low": 1.1140},
    {"name": "EUR/AUD", "base": "EUR", "quote": "AUD", "default_high": 1.6250, "default_low": 1.6120},
    {"name": "EUR/CAD", "base": "EUR", "quote": "CAD", "default_high": 1.4850, "default_low": 1.4740},
    {"name": "AUD/CAD", "base": "AUD", "quote": "CAD", "default_high": 0.9220, "default_low": 0.9140},
    {"name": "AUD/NZD", "base": "AUD", "quote": "NZD", "default_high": 1.1080, "default_low": 1.0980},
    {"name": "USD/SGD", "base": "USD", "quote": "SGD", "default_high": 1.3480, "default_low": 1.3410},
    {"name": "USD/HKD", "base": "USD", "quote": "HKD", "default_high": 7.7850, "default_low": 7.7780},
    {"name": "USD/CNH", "base": "USD", "quote": "CNH", "default_high": 7.2550, "default_low": 7.2350},
]

ACCOUNT_CURRENCIES = ["USD", "EUR", "GBP", "JPY", "CHF", "AUD", "CAD", "NZD"]

LEVERAGE_OPTIONS = [
    "1:1", "2:1", "5:1", "10:1", "20:1", "50:1", "100:1", "500:1",
    "1000:1", "2000:1", "3000:1"
]


# ==============================================================================
# CORE POSITION SIZING ENGINE (Tyler Katz's Exact Mathematical Parity)
# ==============================================================================
def calculate_single_position(
    available_margin: float,
    leverage: float,
    risk_amount: float,
    base_price: float,
    stop_loss_pips: float,
    home_quote_rate: float,
    quote_currency: str,
    home_currency: str,
    base_currency: str = "",
) -> tuple:
    """
    Exact implementation of trade.CalculatePositionDetails from upstream fxcalc:
    Returns (units, pip_value_home, max_units, error_message)
    """
    # 1. Pip value in quote currency (0.01 for JPY, 0.10 for XAU/Gold, 0.0001 for standard)
    if quote_currency == "JPY":
        pip_value = 0.01
    elif quote_currency == "XAU" or base_currency == "XAU":
        pip_value = 0.10
    else:
        pip_value = 0.0001

    # 2. Stop loss distance in price terms
    stop_loss_distance = stop_loss_pips * pip_value

    if stop_loss_distance <= 0 or home_quote_rate <= 0:
        return 0, 0.0, 0, "Invalid stop loss distance or conversion rate"

    # 3. Position size based on risk
    position_size = risk_amount / (stop_loss_distance * home_quote_rate)

    # 4. Maximum position size based on remaining margin
    remaining_margin = available_margin - risk_amount
    margin_rate = 1.0 / leverage if leverage > 0 else 1.0

    if base_currency == home_currency:
        base_to_home_rate = 1.0
    elif quote_currency == home_currency:
        base_to_home_rate = base_price
    else:
        base_to_home_rate = base_price * home_quote_rate

    if base_to_home_rate <= 0 or margin_rate <= 0:
        return 0, 0.0, 0, "Invalid price or leverage rate"

    max_units = remaining_margin / (margin_rate * base_to_home_rate)

    # 5. Check if we can achieve desired risk (1% tolerance)
    units_int = int(position_size)
    actual_pip_value = pip_value * float(units_int) * home_quote_rate
    actual_risk = actual_pip_value * stop_loss_pips

    if actual_risk < risk_amount * 0.99:
        return 0, 0.0, int(max_units), "Insufficient margin - reduce margin risk or increase stop loss PIPs"

    # 6. Check if position exceeds max units
    if position_size > max_units:
        return 0, 0.0, int(max_units), "Insufficient margin - reduce margin risk or increase stop loss PIPs"

    # 7. Pip value for position in home currency
    pip_value_in_home = pip_value * float(units_int) * home_quote_rate

    return units_int, pip_value_in_home, int(max_units), ""


def calculate_full_analysis(
    account_currency: str,
    available_margin: float,
    leverage_str: str,
    instrument_name: str,
    risk_amount: float,
    stop_loss_pips: float,
    high_price: float,
    low_price: float,
    home_quote_rate: float = 1.0
) -> dict:
    """
    Computes High, Low, and Average Position details, lot conversions,
    margin utilization, and Worst-Case Margin Available (WCMA).
    """
    pair_info = next((p for p in SUPPORTED_PAIRS if p["name"] == instrument_name), SUPPORTED_PAIRS[0])
    base_curr = pair_info["base"]
    quote_curr = pair_info["quote"]

    try:
        leverage = float(leverage_str.split(":")[0])
    except Exception:
        leverage = 50.0

    is_base_equal_home = (base_curr == account_currency)

    # If base matches account currency, force price to 1.0 (matching upstream)
    if is_base_equal_home:
        high_price = 1.0
        low_price = 1.0

    # High Price Calculation
    high_units, high_pv, max_high, err_high = calculate_single_position(
        available_margin=available_margin,
        leverage=leverage,
        risk_amount=risk_amount,
        base_price=high_price,
        stop_loss_pips=stop_loss_pips,
        home_quote_rate=home_quote_rate,
        quote_currency=quote_curr,
        home_currency=account_currency,
        base_currency=base_curr
    )

    if err_high:
        return {"error": err_high}

    # Low Price Calculation
    low_units, low_pv, max_low, err_low = calculate_single_position(
        available_margin=available_margin,
        leverage=leverage,
        risk_amount=risk_amount,
        base_price=low_price,
        stop_loss_pips=stop_loss_pips,
        home_quote_rate=home_quote_rate,
        quote_currency=quote_curr,
        home_currency=account_currency,
        base_currency=base_curr
    )

    if err_low:
        return {"error": err_low}

    # Average Calculation
    avg_units = int((high_units + low_units) / 2)
    avg_pv = (high_pv + low_pv) / 2.0
    max_units = int((max_high + max_low) / 2)

    avg_price = (high_price + low_price) / 2.0
    margin_used = (float(avg_units) * avg_price) / leverage if leverage > 0 else 0.0
    wcma = available_margin - margin_used - risk_amount
    utilization_pct = (float(avg_units) / float(max_units) * 100.0) if max_units > 0 else 0.0

    # Lots calculation (100k standard units, 100 oz for Gold)
    unit_per_lot = 100.0 if base_curr == "XAU" else 100000.0
    avg_lots = avg_units / unit_per_lot
    high_lots = high_units / unit_per_lot
    low_lots = low_units / unit_per_lot
    max_lots = max_units / unit_per_lot

    return {
        "account_currency": account_currency,
        "available_margin": available_margin,
        "leverage": leverage,
        "instrument": instrument_name,
        "base_currency": base_curr,
        "quote_currency": quote_curr,
        "is_base_equal_home": is_base_equal_home,
        "risk_amount": risk_amount,
        "stop_loss_pips": stop_loss_pips,
        "high_price": high_price,
        "low_price": low_price,
        "avg_price": avg_price,
        "high_units": high_units,
        "high_lots": high_lots,
        "high_pip_value": high_pv,
        "max_high_units": max_high,
        "low_units": low_units,
        "low_lots": low_lots,
        "low_pip_value": low_pv,
        "max_low_units": max_low,
        "avg_units": avg_units,
        "avg_lots": avg_lots,
        "avg_pip_value": avg_pv,
        "max_units": max_units,
        "max_lots": max_lots,
        "margin_used": margin_used,
        "wcma": wcma,
        "position_utilization": utilization_pct,
        "error": ""
    }


# ==============================================================================
# PURE OPTICAL CRYSTAL GLASS FXCALC WIDGET (100% Upstream Feature Parity)
# ==============================================================================
class FXCalcWidget(Gtk.Box):
    def __init__(self, on_close=None):
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=5)
        self.on_close = on_close
        self._apply_glass_css()

        # ── Window Title & Header ──
        header_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        header_lbl = Gtk.Label()
        header_lbl.set_markup("<span size='10000' weight='bold' color='#00ff66'>⚡ FX POSITION &amp; RISK ENGINE</span>")
        header_lbl.set_halign(Gtk.Align.START)
        header_box.pack_start(header_lbl, True, True, 0)

        if self.on_close:
            close_btn = Gtk.Button(label="✕")
            close_btn.get_style_context().add_class("close-btn")
            close_btn.connect("clicked", lambda *_: self.on_close())
            header_box.pack_end(close_btn, False, False, 0)

        self.pack_start(header_box, False, False, 0)

        # Scrolled window container for responsive safety on all displays
        scroll = Gtk.ScrolledWindow()
        scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        scroll.set_shadow_type(Gtk.ShadowType.NONE)

        root_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        scroll.add(root_box)
        self.pack_start(scroll, True, True, 0)

        # ── 1. ACCOUNT CONFIGURATION ──
        acct_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        root_box.pack_start(acct_box, False, False, 0)

        acct_title = Gtk.Label()
        acct_title.set_markup("<span size='8500' weight='bold' color='#00ff66'>ACCOUNT CONFIGURATION</span>")
        acct_title.set_halign(Gtk.Align.START)
        acct_box.pack_start(acct_title, False, False, 0)

        # Grid for Account Settings
        acct_grid = Gtk.Grid()
        acct_grid.set_column_spacing(8)
        acct_grid.set_row_spacing(1)
        acct_grid.set_column_homogeneous(True)
        acct_box.pack_start(acct_grid, False, False, 0)

        # Currency Field
        lbl_curr = Gtk.Label(label="Currency")
        lbl_curr.get_style_context().add_class("field-label")
        lbl_curr.set_halign(Gtk.Align.START)
        acct_grid.attach(lbl_curr, 0, 0, 1, 1)

        self.curr_combo = Gtk.ComboBoxText()
        for c in ACCOUNT_CURRENCIES:
            self.curr_combo.append_text(c)
        self.curr_combo.set_active(0)  # Default USD
        self.curr_combo.connect("changed", self._on_currency_or_instrument_changed)
        acct_grid.attach(self.curr_combo, 0, 1, 1, 1)

        # Leverage Field
        lbl_lev = Gtk.Label(label="Leverage")
        lbl_lev.get_style_context().add_class("field-label")
        lbl_lev.set_halign(Gtk.Align.START)
        acct_grid.attach(lbl_lev, 1, 0, 1, 1)

        self.lev_combo = Gtk.ComboBoxText()
        for lev in LEVERAGE_OPTIONS:
            self.lev_combo.append_text(lev)
        self.lev_combo.set_active(5)  # Default 50:1
        self.lev_combo.connect("changed", lambda *_: self._on_calculate_clicked(None))
        acct_grid.attach(self.lev_combo, 1, 1, 1, 1)

        # Available Margin Field
        lbl_margin = Gtk.Label(label="Available Margin")
        lbl_margin.get_style_context().add_class("field-label")
        lbl_margin.set_halign(Gtk.Align.START)
        acct_grid.attach(lbl_margin, 0, 2, 2, 1)

        self.margin_entry = Gtk.Entry()
        self.margin_entry.set_placeholder_text("Available margin")
        self.margin_entry.set_text("10000")
        self.margin_entry.connect("activate", self._on_calculate_clicked)
        acct_grid.attach(self.margin_entry, 0, 3, 2, 1)

        # ── SEPARATOR ──
        sep1 = Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL)
        sep1.get_style_context().add_class("glass-sep")
        root_box.pack_start(sep1, False, False, 1)

        # ── 2. TRADE PARAMETERS ──
        trade_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        root_box.pack_start(trade_box, False, False, 0)

        trade_title = Gtk.Label()
        trade_title.set_markup("<span size='8500' weight='bold' color='#00ff66'>TRADE PARAMETERS</span>")
        trade_title.set_halign(Gtk.Align.START)
        trade_box.pack_start(trade_title, False, False, 0)

        # Instrument Field
        lbl_inst = Gtk.Label(label="Instrument")
        lbl_inst.get_style_context().add_class("field-label")
        lbl_inst.set_halign(Gtk.Align.START)
        trade_box.pack_start(lbl_inst, False, False, 0)

        self.inst_combo = Gtk.ComboBoxText()
        for p in SUPPORTED_PAIRS:
            self.inst_combo.append_text(p["name"])
        self.inst_combo.set_active(0)  # Default EUR/USD
        self.inst_combo.connect("changed", self._on_currency_or_instrument_changed)
        trade_box.pack_start(self.inst_combo, False, False, 0)

        # Grid for Trade Parameters (Risk, SL, High, Low)
        trade_grid = Gtk.Grid()
        trade_grid.set_column_spacing(8)
        trade_grid.set_row_spacing(1)
        trade_grid.set_column_homogeneous(True)
        trade_box.pack_start(trade_grid, False, False, 0)

        # Risk Amount Field (Dynamic Label)
        self.lbl_risk = Gtk.Label(label="Risk Amount (USD)")
        self.lbl_risk.get_style_context().add_class("field-label")
        self.lbl_risk.set_halign(Gtk.Align.START)
        trade_grid.attach(self.lbl_risk, 0, 0, 1, 1)

        self.risk_entry = Gtk.Entry()
        self.risk_entry.set_placeholder_text("Risk amount")
        self.risk_entry.set_text("250")
        self.risk_entry.connect("activate", self._on_calculate_clicked)
        trade_grid.attach(self.risk_entry, 0, 1, 1, 1)

        # Stop Loss (PIPs) Field
        lbl_sl = Gtk.Label(label="Stop Loss (PIPs)")
        lbl_sl.get_style_context().add_class("field-label")
        lbl_sl.set_halign(Gtk.Align.START)
        trade_grid.attach(lbl_sl, 1, 0, 1, 1)

        self.sl_entry = Gtk.Entry()
        self.sl_entry.set_placeholder_text("Stop loss in PIPs")
        self.sl_entry.set_text("20")
        self.sl_entry.connect("activate", self._on_calculate_clicked)
        trade_grid.attach(self.sl_entry, 1, 1, 1, 1)

        # High Price Field
        lbl_hp = Gtk.Label(label="High Price")
        lbl_hp.get_style_context().add_class("field-label")
        lbl_hp.set_halign(Gtk.Align.START)
        trade_grid.attach(lbl_hp, 0, 2, 1, 1)

        self.hp_entry = Gtk.Entry()
        self.hp_entry.set_placeholder_text("High price")
        self.hp_entry.set_text("1.031")
        self.hp_entry.connect("activate", self._on_calculate_clicked)
        trade_grid.attach(self.hp_entry, 0, 3, 1, 1)

        # Low Price Field
        lbl_lp = Gtk.Label(label="Low Price")
        lbl_lp.get_style_context().add_class("field-label")
        lbl_lp.set_halign(Gtk.Align.START)
        trade_grid.attach(lbl_lp, 1, 2, 1, 1)

        self.lp_entry = Gtk.Entry()
        self.lp_entry.set_placeholder_text("Low price")
        self.lp_entry.set_text("1.030")
        self.lp_entry.connect("activate", self._on_calculate_clicked)
        trade_grid.attach(self.lp_entry, 1, 3, 1, 1)

        # ── 3. CALCULATE BUTTON ──
        self.calc_btn = Gtk.Button(label="⚡ CALCULATE POSITION")
        self.calc_btn.get_style_context().add_class("calc-button")
        self.calc_btn.connect("clicked", self._on_calculate_clicked)
        root_box.pack_start(self.calc_btn, False, False, 2)

        # Error notification label
        self.error_label = Gtk.Label()
        self.error_label.get_style_context().add_class("error-label")
        self.error_label.set_halign(Gtk.Align.CENTER)
        self.error_label.set_no_show_all(True)
        root_box.pack_start(self.error_label, False, False, 0)

        # ── SEPARATOR ──
        sep2 = Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL)
        sep2.get_style_context().add_class("glass-sep")
        root_box.pack_start(sep2, False, False, 1)

        # ── 4. RESULTS SECTION ──
        res_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        root_box.pack_start(res_box, False, False, 0)

        res_title = Gtk.Label()
        res_title.set_markup("<span size='8500' weight='bold' color='#00ff66'>POSITION &amp; RISK RESULTS</span>")
        res_title.set_halign(Gtk.Align.START)
        res_box.pack_start(res_title, False, False, 0)

        # Position Size Main Average
        self.pos_avg_lbl = Gtk.Label()
        self.pos_avg_lbl.set_halign(Gtk.Align.START)
        self.pos_avg_lbl.get_style_context().add_class("result-item-main")
        res_box.pack_start(self.pos_avg_lbl, False, False, 0)

        # Position Size High & Low
        self.pos_high_lbl = Gtk.Label()
        self.pos_high_lbl.set_halign(Gtk.Align.START)
        self.pos_high_lbl.get_style_context().add_class("result-item")
        res_box.pack_start(self.pos_high_lbl, False, False, 0)

        self.pos_low_lbl = Gtk.Label()
        self.pos_low_lbl.set_halign(Gtk.Align.START)
        self.pos_low_lbl.get_style_context().add_class("result-item")
        res_box.pack_start(self.pos_low_lbl, False, False, 0)

        # Max Position
        self.max_pos_lbl = Gtk.Label()
        self.max_pos_lbl.set_halign(Gtk.Align.START)
        self.max_pos_lbl.get_style_context().add_class("result-item-sub")
        res_box.pack_start(self.max_pos_lbl, False, False, 0)

        # Detailed Telemetry Grid (2x2)
        det_grid = Gtk.Grid()
        det_grid.set_column_spacing(8)
        det_grid.set_row_spacing(1)
        det_grid.set_column_homogeneous(True)
        res_box.pack_start(det_grid, False, False, 2)

        self.det_pv_lbl = Gtk.Label()
        self.det_pv_lbl.set_halign(Gtk.Align.START)
        self.det_pv_lbl.get_style_context().add_class("result-detail")
        det_grid.attach(self.det_pv_lbl, 0, 0, 1, 1)

        self.det_margin_lbl = Gtk.Label()
        self.det_margin_lbl.set_halign(Gtk.Align.START)
        self.det_margin_lbl.get_style_context().add_class("result-detail")
        det_grid.attach(self.det_margin_lbl, 1, 0, 1, 1)

        self.det_wcma_lbl = Gtk.Label()
        self.det_wcma_lbl.set_halign(Gtk.Align.START)
        self.det_wcma_lbl.get_style_context().add_class("result-detail")
        det_grid.attach(self.det_wcma_lbl, 0, 1, 1, 1)

        self.det_util_lbl = Gtk.Label()
        self.det_util_lbl.set_halign(Gtk.Align.START)
        self.det_util_lbl.get_style_context().add_class("result-detail")
        det_grid.attach(self.det_util_lbl, 1, 1, 1, 1)

        # Initial trigger to setup price entries and calculate default results
        self._on_currency_or_instrument_changed()
        self._on_calculate_clicked(None)

    def _apply_glass_css(self):
        css_data = b"""
        window, scrolledwindow, viewport {
            background-color: transparent;
            border: none;
            padding: 0;
            margin: 0;
        }
        .glass-sep {
            background: linear-gradient(90deg, rgba(0, 255, 102, 0.40), rgba(0, 243, 255, 0.12), transparent);
            min-height: 1px;
            border: none;
            margin-top: 2px;
            margin-bottom: 2px;
        }
        .field-label {
            font-style: italic;
            font-size: 8.5px;
            color: #94a3b8;
            margin-bottom: 1px;
        }
        entry {
            background-color: rgba(6, 14, 24, 0.65);
            color: #ffffff;
            border: 1px solid rgba(0, 243, 255, 0.28);
            border-radius: 4px;
            padding: 3px 6px;
            font-size: 10.5px;
            min-height: 24px;
        }
        entry:focus {
            border: 1px solid #00ff66;
            box-shadow: 0 0 6px rgba(0, 255, 102, 0.45);
        }
        entry:disabled {
            background-color: rgba(12, 18, 26, 0.25);
            color: #556270;
            border: 1px solid rgba(255, 255, 255, 0.08);
        }
        combobox button {
            background-color: rgba(6, 14, 24, 0.65);
            color: #ffffff;
            border: 1px solid rgba(0, 243, 255, 0.28);
            border-radius: 4px;
            padding: 2px 6px;
            font-size: 10.5px;
            min-height: 24px;
        }
        combobox button:focus {
            border: 1px solid #00ff66;
        }
        .calc-button {
            background: linear-gradient(135deg, #00ff66, #00d4ff);
            color: #030810;
            font-weight: 800;
            font-size: 10.5px;
            letter-spacing: 0.5px;
            border-radius: 4px;
            padding: 5px 0px;
            border: none;
            box-shadow: 0 0 10px rgba(0, 255, 102, 0.35);
            min-height: 26px;
        }
        .calc-button:hover {
            background: linear-gradient(135deg, #00ff88, #33e4ff);
            box-shadow: 0 0 16px rgba(0, 255, 136, 0.55);
        }
        .close-btn {
            background: rgba(255, 255, 255, 0.08);
            color: #cbd5e1;
            border: 1px solid rgba(255, 255, 255, 0.20);
            border-radius: 12px;
            padding: 1px 7px;
            font-size: 9.5px;
        }
        .close-btn:hover {
            background: rgba(255, 51, 89, 0.35);
            border-color: #ff3359;
            color: #ffffff;
        }
        .error-label {
            color: #ff3359;
            font-weight: bold;
            font-size: 10px;
        }
        .result-item-main {
            color: #00ff66;
            font-size: 10.5px;
            font-weight: bold;
        }
        .result-item {
            color: #7dd3fc;
            font-size: 9.5px;
        }
        .result-item-sub {
            color: #94a3b8;
            font-size: 9px;
        }
        .result-detail {
            font-size: 9px;
            color: #94a3b8;
        }
        """
        provider = Gtk.CssProvider()
        provider.load_from_data(css_data)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
        )

    def _on_currency_or_instrument_changed(self, *_):
        inst_name = self.inst_combo.get_active_text() or "EUR/USD"
        acct_curr = self.curr_combo.get_active_text() or "USD"

        # Update Risk Label
        self.lbl_risk.set_text(f"Risk Amount ({acct_curr})")

        pair_info = next((p for p in SUPPORTED_PAIRS if p["name"] == inst_name), SUPPORTED_PAIRS[0])
        base_curr = pair_info["base"]

        # Exactly matching upstream: if baseCurrency == accountCurrency, disable High/Low and set to 1.0
        if base_curr == acct_curr:
            self.hp_entry.set_text("1.0")
            self.lp_entry.set_text("1.0")
            self.hp_entry.set_sensitive(False)
            self.lp_entry.set_sensitive(False)
        else:
            self.hp_entry.set_sensitive(True)
            self.lp_entry.set_sensitive(True)
            # Only reset if currently 1.0
            if self.hp_entry.get_text() in ["", "1.0", "1"]:
                self.hp_entry.set_text(str(pair_info["default_high"]))
            if self.lp_entry.get_text() in ["", "1.0", "1"]:
                self.lp_entry.set_text(str(pair_info["default_low"]))

        self._on_calculate_clicked(None)

    def _on_calculate_clicked(self, _):
        # 1. Parse and validate inputs
        try:
            available_margin = float(self.margin_entry.get_text().strip())
            risk_amount = float(self.risk_entry.get_text().strip())
            stop_loss = float(self.sl_entry.get_text().strip())
            high_price = float(self.hp_entry.get_text().strip())
            low_price = float(self.lp_entry.get_text().strip())
        except ValueError:
            self._show_error("Please enter valid numbers")
            return

        if available_margin <= 0:
            self._show_error("Available margin must be positive")
            return
        if risk_amount <= 0 or risk_amount > available_margin:
            self._show_error("Risk amount must be positive and less than available margin")
            return
        if stop_loss <= 0:
            self._show_error("Stop loss must be positive")
            return
        if high_price <= 0 or low_price <= 0:
            self._show_error("Prices must be positive")
            return
        if low_price > high_price:
            self._show_error("Low price cannot be higher than high price")
            return

        acct_curr = self.curr_combo.get_active_text() or "USD"
        lev_str = self.lev_combo.get_active_text() or "50:1"
        inst_name = self.inst_combo.get_active_text() or "EUR/USD"

        res = calculate_full_analysis(
            account_currency=acct_curr,
            available_margin=available_margin,
            leverage_str=lev_str,
            instrument_name=inst_name,
            risk_amount=risk_amount,
            stop_loss_pips=stop_loss,
            high_price=high_price,
            low_price=low_price
        )

        if res.get("error"):
            self._show_error(res["error"])
            return

        self.error_label.hide()

        # Display results matching upstream behavior
        if res["is_base_equal_home"]:
            self.pos_high_lbl.hide()
            self.pos_low_lbl.hide()
            self.pos_avg_lbl.show()
            self.pos_avg_lbl.set_markup(
                f"<span color='#00ff66'>Position: <b>{res['avg_units']:,} units</b> ({res['avg_lots']:.2f} Lots)</span>"
            )
        else:
            self.pos_high_lbl.show()
            self.pos_low_lbl.show()
            self.pos_avg_lbl.show()

            self.pos_avg_lbl.set_markup(
                f"<span color='#00ff66'>Avg Pos: <b>{res['avg_units']:,} units</b> ({res['avg_lots']:.2f} Lots)</span>"
            )
            self.pos_high_lbl.set_markup(
                f"<span color='#7dd3fc'>High Pos: <b>{res['high_units']:,} units</b> ({res['high_lots']:.2f} Lots)</span>"
            )
            self.pos_low_lbl.set_markup(
                f"<span color='#7dd3fc'>Low Pos : <b>{res['low_units']:,} units</b> ({res['low_lots']:.2f} Lots)</span>"
            )

        self.max_pos_lbl.set_markup(
            f"<span color='#94a3b8'>Max Cap : <b>{res['max_units']:,} units</b> ({res['max_lots']:.2f} Lots)</span>"
        )

        # Detailed breakdown
        self.det_pv_lbl.set_markup(f"Pip Val: <span color='#00ff66' weight='bold'>{res['avg_pip_value']:.2f} {acct_curr}</span>")
        self.det_margin_lbl.set_markup(f"Margin: <span color='#00ff66' weight='bold'>{res['margin_used']:.2f} {acct_curr}</span>")
        self.det_wcma_lbl.set_markup(f"WCMA: <span color='#00ff66' weight='bold'>{res['wcma']:.2f} {acct_curr}</span>")
        self.det_util_lbl.set_markup(f"Util: <span color='#00ff66' weight='bold'>{res['position_utilization']:.1f}%</span>")

    def _show_error(self, msg: str):
        self.error_label.set_text(msg)
        self.error_label.show()
        self.pos_high_lbl.set_text("")
        self.pos_avg_lbl.set_text("")
        self.pos_low_lbl.set_text("")
        self.max_pos_lbl.set_text("")
        self.det_pv_lbl.set_text("")
        self.det_margin_lbl.set_text("")
        self.det_wcma_lbl.set_text("")
        self.det_util_lbl.set_text("")


# ==============================================================================
# CLI DISPATCHER
# ==============================================================================
def main():
    parser = argparse.ArgumentParser(description="Flowork OS FX Position Size & Risk Calculator")
    parser.add_argument("--calc", action="store_true", help="Calculate position in headless CLI mode and output JSON")
    parser.add_argument("--account", type=str, default="USD", help="Account currency (default: USD)")
    parser.add_argument("--margin", type=float, default=10000.0, help="Available margin (default: 10000)")
    parser.add_argument("--leverage", type=str, default="50:1", help="Account leverage (default: 50:1)")
    parser.add_argument("--pair", type=str, default="EUR/USD", help="Trading pair (default: EUR/USD)")
    parser.add_argument("--risk", type=float, default=250.0, help="Risk amount in account currency (default: 250)")
    parser.add_argument("--sl", type=float, default=20.0, help="Stop loss in pips (default: 20)")
    parser.add_argument("--high", type=float, default=1.031, help="High price (default: 1.031)")
    parser.add_argument("--low", type=float, default=1.030, help="Low price (default: 1.030)")

    args = parser.parse_args()

    if args.calc:
        res = calculate_full_analysis(
            account_currency=args.account,
            available_margin=args.margin,
            leverage_str=args.leverage,
            instrument_name=args.pair,
            risk_amount=args.risk,
            stop_loss_pips=args.sl,
            high_price=args.high,
            low_price=args.low
        )
        print(json.dumps(res, indent=2))
        return 0

    parser.print_help()
    return 0


if __name__ == "__main__":
    sys.exit(main())
