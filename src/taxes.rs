//! Take-home pay: an estimate of income tax and employee contributions.
//!
//! Hungary, 2026: Szja tv. (1995. évi CXVII.) 29/A–29/F. §.
//! Hungary, 2027: the same law as amended by 2026. évi LXXVII. törvény, 33–44. §.
use crate::error::{fail, Res};
use crate::store::*;
use crate::util::day_number;
use serde::Serialize;

/// Amounts are in hundredths of a forint.
const FT: u64 = 100;

const HUNGARY: [TaxYear; 2] = [
    TaxYear {
        year: 2026,
        income_tax: 1500,
        contribution: 1850,
        wage_credit: 0,
        minimum_wage: 322_800 * FT,
        under_25: 715_765 * FT,
        mothers: None,
        // 15% of the 133 340, 266 660 and 440 000 forints taken off the tax base.
        children: [20_001 * FT, 39_999 * FT, 66_000 * FT],
    },
    TaxYear {
        year: 2027,
        income_tax: 1500,
        contribution: 1850,
        wage_credit: 600,
        minimum_wage: 347_000 * FT,
        under_25: 768_280 * FT,
        mothers: Some(1_000_000 * FT),
        children: [20_000 * FT, 40_000 * FT, 66_000 * FT],
    },
];

/// What still has to be checked about a year's built-in rules.
fn note(year: i64) -> Option<&'static str> {
    (year == 2027).then_some("The 2027 minimum wage of 347,000 forints was agreed in November 2026, but its decree was not out yet when these rates were added. Check it in Settings and save it.")
}

/// Every year with rules. Those entered in the settings replace the built-in ones.
pub fn years(s: &Settings) -> Vec<TaxYear> {
    let own = |year| s.tax_years.iter().any(|t| t.year == year);
    let mut v: Vec<TaxYear> = HUNGARY.into_iter().filter(|t| !own(t.year)).chain(s.tax_years.iter().cloned()).collect();
    v.sort_by_key(|t| t.year);
    v
}

/// The rules for a year, or without them the latest earlier ones.
pub fn rules(years: &[TaxYear], year: i64) -> &TaxYear {
    years.iter().rev().find(|t| t.year <= year).unwrap_or(&years[0])
}

pub fn note_for(s: &Settings, year: i64) -> Option<&'static str> {
    note(year).filter(|_| !s.tax_years.iter().any(|t| t.year == year))
}

/// The country whose taxes a person pays. The amounts only make sense in its currency.
pub fn country_of(u: &User, s: &Settings) -> Country {
    if s.currency == "HUF" { u.tax.country.unwrap_or(s.country) } else { Country::None }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct TakeHome {
    pub income_tax: u64,
    pub contribution: u64,
    pub net: u64,
}

/// A share of an amount, rounded to a whole forint. The rate is in hundredths of a percent.
fn percent(amount: u64, rate: u64) -> u64 {
    ((amount as u128 * rate as u128 + 5000 * FT as u128) / (10_000 * FT as u128)) as u64 * FT
}

/// What is left of one month's gross pay. `month` is `YYYY-MM`.
pub fn take_home(gross: u64, p: &TaxProfile, month: &str, t: &TaxYear) -> TakeHome {
    // The credit grows with the wage up to the minimum wage, and is gone at twice that.
    let credited = gross.min((2 * t.minimum_wage).saturating_sub(gross));
    let mut tax = percent(gross, t.income_tax).saturating_sub(percent(credited, t.wage_credit));
    let mut exempt = |limit: Option<u64>| tax = tax.saturating_sub(percent(limit.map_or(gross, |l| gross.min(l)), t.income_tax));
    if p.mother {
        exempt(t.mothers);
    }
    // The month of the 25th birthday still counts.
    if p.turns_25.as_deref().is_some_and(|m| month <= m) {
        exempt(Some(t.under_25));
    }
    // What the tax is too low for comes off the contributions.
    let family = match p.children as usize {
        0 => 0,
        n => n as u64 * t.children[n.min(3) - 1],
    };
    let left = family.saturating_sub(tax);
    let income_tax = tax.saturating_sub(family);
    let contribution = percent(gross, t.contribution).saturating_sub(left);
    TakeHome { income_tax, contribution, net: gross - income_tax - contribution }
}

pub fn valid_profile(p: TaxProfile) -> Res<TaxProfile> {
    if p.children > 20 {
        return Err(fail(400, "Enter at most 20 children."));
    }
    if let Some(m) = &p.turns_25 {
        day_number(&format!("{m}-01")).map_err(|_| fail(400, "Enter the month of the 25th birthday as year and month, such as 2027-03."))?;
    }
    Ok(p)
}

/// Adds a year's rules, or replaces them.
pub fn save_year(tx: &impl WriteTx, t: TaxYear) -> Res<()> {
    if !(HUNGARY[0].year..=2100).contains(&t.year) {
        return Err(fail(400, format!("Tax rates start with {}.", HUNGARY[0].year)));
    }
    if t.income_tax + t.contribution > 10_000 || t.wage_credit > t.income_tax {
        return Err(fail(400, "These rates are too high. Tax and contributions can’t be more than the pay, nor the wage credit more than the tax."));
    }
    let amounts = [t.minimum_wage, t.under_25, t.mothers.unwrap_or(0), t.children[0], t.children[1], t.children[2]];
    if amounts.iter().any(|a| *a > 1_000_000_000 * FT) {
        return Err(fail(400, "One of these amounts is too high."));
    }
    let mut s = tx.settings()?;
    s.tax_years.retain(|x| x.year != t.year);
    s.tax_years.push(t);
    tx.put_named("settings", &s)
}

/// Goes back to the built-in rules, or removes a year that has none.
pub fn reset_year(tx: &impl WriteTx, year: i64) -> Res<()> {
    let mut s = tx.settings()?;
    s.tax_years.retain(|t| t.year != year);
    tx.put_named("settings", &s)
}

#[derive(Serialize)]
pub struct YearRow {
    #[serde(flatten)]
    pub rules: TaxYear,
    pub built_in: bool,
    /// Entered in the settings.
    pub own: bool,
    pub note: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Overview {
    /// Whether anyone's take-home pay is worked out with these.
    pub used: bool,
    pub years: Vec<YearRow>,
}

pub fn overview(tx: &impl Tx) -> Res<Overview> {
    let s = tx.settings()?;
    let used = s.country == Country::Hungary || tx.all::<User>(USERS)?.iter().any(|u| u.tax.country == Some(Country::Hungary));
    let row = |rules: TaxYear| YearRow {
        built_in: HUNGARY.iter().any(|t| t.year == rules.year),
        own: s.tax_years.iter().any(|t| t.year == rules.year),
        note: note_for(&s, rules.year),
        rules,
    };
    Ok(Overview { used, years: years(&s).into_iter().map(row).collect() })
}
