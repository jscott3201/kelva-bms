//! A coil: the rise of temperature that it gives to the air, and its two limits.

use crate::lagged;
use crate::params::CoilParams;
use crate::state::{Coil, Limit};

/// What goes through a coil.
pub(crate) struct Through {
    /// The temperature of the entering air, °C.
    pub(crate) air: f64,
    /// The heat that the airflow carries for each kelvin, kW/K.
    pub(crate) carries: f64,
    /// How far the valve is open.
    pub(crate) valve: f64,
    /// The temperature of the water, °C.
    pub(crate) water: f64,
}

impl CoilParams {
    /// What the coil does to the air. `rise` is its rise of temperature without a limit, which goes toward what the
    /// valve and the water ask for with a time constant of `coil_s`.
    ///
    /// Both limits come after the lag and leave `rise` alone, because what they look at can jump from one step to the
    /// next: the airflow for the capacity, the entering air and the water for the other.
    pub(crate) fn pass(&self, rise: &mut f64, coil_s: f64, through: &Through) -> Coil {
        let &Through {
            air,
            carries,
            valve,
            water,
        } = through;
        *rise = lagged(*rise, self.effectiveness * valve * (water - air), coil_s);
        let mut coil = Coil {
            leaving_air: air + *rise,
            heat: carries * *rise,
            limit: Limit::None,
        };
        // Heat is compared, and not the rise. Where the limit holds there is enough airflow to divide by: with too
        // little the heat is small, and the limit does not hold.
        if coil.heat > self.capacity {
            coil = at_capacity(self.capacity, air, carries);
        } else if coil.heat < -self.capacity {
            coil = at_capacity(-self.capacity, air, carries);
        }
        let (coldest, warmest) = if water < air {
            (water, air)
        } else {
            (air, water)
        };
        let held_at = if coil.leaving_air < coldest {
            coldest
        } else if coil.leaving_air > warmest {
            warmest
        } else {
            return coil;
        };
        Coil {
            leaving_air: held_at,
            heat: carries * (held_at - air),
            limit: Limit::Water,
        }
    }
}

/// A coil that gives `heat`, which is all it has.
fn at_capacity(heat: f64, air: f64, carries: f64) -> Coil {
    Coil {
        leaving_air: air + heat / carries,
        heat,
        limit: Limit::Capacity,
    }
}
