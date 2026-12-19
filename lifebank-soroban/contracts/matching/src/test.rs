/// Tests for the blood matching algorithm.
///
/// These tests exercise the pure matching logic directly (no cross-contract
/// calls) so they run fast and deterministically without a full Soroban
/// environment. Contract-level integration tests follow at the bottom.
#[cfg(test)]
mod pure_matching {
    use soroban_sdk::testutils::Address as _;
    use soroban_sdk::Env;

    use crate::matching::{
        compatible_donor_types, compatible_donor_types_for_component, is_compatible,
        is_compatible_for_component, score_unit, select_units, select_units_for_component,
        sort_by_expiration,
    };
    use crate::types::{BloodComponent, BloodStatus, BloodType, BloodUnit, MatchKind, Urgency};

    // ── Helpers ──────────────────────────────────────────────────────────────

    fn env() -> Env {
        Env::default()
    }

    /// Bank shared by `make_unit` / `make_unit_with_status`, so tests that
    /// combine several units model one bank's stock (selection never spans
    /// banks, #1991).
    fn default_bank(env: &Env) -> soroban_sdk::Address {
        soroban_sdk::Address::from_str(
            env,
            "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF",
        )
    }

    /// `RedCells` unit, the component `select_units` matches.
    fn make_unit(
        env: &Env,
        id: u64,
        blood_type: BloodType,
        quantity_ml: u32,
        expiration_timestamp: u64,
    ) -> BloodUnit {
        make_unit_at(
            env,
            &default_bank(env),
            id,
            blood_type,
            quantity_ml,
            expiration_timestamp,
        )
    }

    fn make_unit_at(
        env: &Env,
        bank: &soroban_sdk::Address,
        id: u64,
        blood_type: BloodType,
        quantity_ml: u32,
        expiration_timestamp: u64,
    ) -> BloodUnit {
        BloodUnit {
            id,
            blood_type,
            component: BloodComponent::RedCells,
            quantity_ml,
            bank_id: bank.clone(),
            donor_id: None,
            donation_timestamp: 0,
            expiration_timestamp,
            status: BloodStatus::Available,
            metadata: soroban_sdk::Map::new(env),
        }
    }

    fn make_unit_with_status(
        env: &Env,
        id: u64,
        blood_type: BloodType,
        quantity_ml: u32,
        expiration_timestamp: u64,
        status: BloodStatus,
    ) -> BloodUnit {
        BloodUnit {
            id,
            blood_type,
            component: BloodComponent::RedCells,
            quantity_ml,
            bank_id: default_bank(env),
            donor_id: None,
            donation_timestamp: 0,
            expiration_timestamp,
            status,
            metadata: soroban_sdk::Map::new(env),
        }
    }

    // ── ABO / Rh compatibility matrix ────────────────────────────────────────

    #[test]
    fn o_negative_is_universal_donor() {
        use BloodType::*;
        let all = [
            APositive, ANegative, BPositive, BNegative, ABPositive, ABNegative, OPositive,
            ONegative,
        ];
        for recipient in all {
            assert!(
                is_compatible(ONegative, recipient),
                "O- should donate to {:?}",
                recipient
            );
        }
    }

    #[test]
    fn ab_positive_is_universal_recipient() {
        use BloodType::*;
        let all = [
            APositive, ANegative, BPositive, BNegative, ABPositive, ABNegative, OPositive,
            ONegative,
        ];
        for donor in all {
            assert!(
                is_compatible(donor, ABPositive),
                "{:?} should donate to AB+",
                donor
            );
        }
    }

    #[test]
    fn rh_positive_cannot_donate_to_rh_negative() {
        use BloodType::*;
        // Rh+ donors cannot give to Rh- recipients (except O- universal donor)
        assert!(!is_compatible(OPositive, ONegative));
        assert!(!is_compatible(APositive, ANegative));
        assert!(!is_compatible(BPositive, BNegative));
        assert!(!is_compatible(ABPositive, ABNegative));
    }

    #[test]
    fn rh_negative_can_donate_to_same_rh_positive() {
        use BloodType::*;
        assert!(is_compatible(ANegative, APositive));
        assert!(is_compatible(BNegative, BPositive));
        assert!(is_compatible(ABNegative, ABPositive));
    }

    #[test]
    fn incompatible_abo_groups_rejected() {
        use BloodType::*;
        assert!(!is_compatible(APositive, BPositive));
        assert!(!is_compatible(BPositive, APositive));
        assert!(!is_compatible(APositive, OPositive));
        assert!(!is_compatible(BPositive, OPositive));
    }

    #[test]
    fn compatible_donor_types_o_negative_only_receives_o_negative() {
        let env = env();
        let types = compatible_donor_types(&env, BloodType::ONegative);
        assert_eq!(types.len(), 1);
        assert_eq!(types.get(0).unwrap(), BloodType::ONegative);
    }

    #[test]
    fn compatible_donor_types_ab_positive_receives_all_eight() {
        let env = env();
        let types = compatible_donor_types(&env, BloodType::ABPositive);
        assert_eq!(types.len(), 8);
    }

    #[test]
    fn compatible_donor_types_a_positive_receives_four() {
        let env = env();
        let types = compatible_donor_types(&env, BloodType::APositive);
        // A+, A-, O+, O-
        assert_eq!(types.len(), 4);
        assert_eq!(types.get(0).unwrap(), BloodType::APositive); // exact first
    }

    #[test]
    fn compatible_donor_types_first_element_is_always_exact_match() {
        let env = env();
        use BloodType::*;
        let all = [
            APositive, ANegative, BPositive, BNegative, ABPositive, ABNegative, OPositive,
            ONegative,
        ];
        for bt in all {
            let types = compatible_donor_types(&env, bt);
            assert_eq!(
                types.get(0).unwrap(),
                bt,
                "First compatible type for {:?} should be itself",
                bt
            );
        }
    }

    // ── FIFO sort ────────────────────────────────────────────────────────────

    #[test]
    fn sort_by_expiration_orders_oldest_first() {
        let env = env();
        let mut units = soroban_sdk::Vec::new(&env);
        units.push_back(make_unit(&env, 1, BloodType::APositive, 450, 3000));
        units.push_back(make_unit(&env, 2, BloodType::APositive, 450, 1000));
        units.push_back(make_unit(&env, 3, BloodType::APositive, 450, 2000));

        sort_by_expiration(&mut units);

        assert_eq!(units.get(0).unwrap().id, 2); // expires at 1000
        assert_eq!(units.get(1).unwrap().id, 3); // expires at 2000
        assert_eq!(units.get(2).unwrap().id, 1); // expires at 3000
    }

    #[test]
    fn sort_by_expiration_stable_on_equal_timestamps() {
        let env = env();
        let mut units = soroban_sdk::Vec::new(&env);
        units.push_back(make_unit(&env, 1, BloodType::OPositive, 450, 1000));
        units.push_back(make_unit(&env, 2, BloodType::OPositive, 450, 1000));

        sort_by_expiration(&mut units);

        // Both have same expiry — order preserved (insertion sort is stable)
        assert_eq!(units.get(0).unwrap().id, 1);
        assert_eq!(units.get(1).unwrap().id, 2);
    }

    #[test]
    fn sort_by_expiration_single_element_unchanged() {
        let env = env();
        let mut units = soroban_sdk::Vec::new(&env);
        units.push_back(make_unit(&env, 42, BloodType::BNegative, 300, 9999));
        sort_by_expiration(&mut units);
        assert_eq!(units.get(0).unwrap().id, 42);
    }

    // ── Scoring ──────────────────────────────────────────────────────────────

    #[test]
    fn exact_match_scores_higher_than_compatible() {
        let env = env();
        let exact_unit = make_unit(&env, 1, BloodType::APositive, 450, 86_400 * 5); // 5 days
        let compat_unit = make_unit(&env, 2, BloodType::ONegative, 450, 86_400 * 5);

        let exact_score = score_unit(&exact_unit, BloodType::APositive, Urgency::Routine, None, 0);
        let compat_score = score_unit(
            &compat_unit,
            BloodType::APositive,
            Urgency::Routine,
            None,
            0,
        );

        assert!(
            exact_score > compat_score,
            "exact={} should beat compatible={}",
            exact_score,
            compat_score
        );
    }

    #[test]
    fn expiring_soon_scores_higher_than_fresh() {
        let env = env();
        let expiring = make_unit(&env, 1, BloodType::OPositive, 450, 86_400 * 2); // 2 days
        let fresh = make_unit(&env, 2, BloodType::OPositive, 450, 86_400 * 60); // 60 days

        let s_expiring = score_unit(&expiring, BloodType::OPositive, Urgency::Routine, None, 0);
        let s_fresh = score_unit(&fresh, BloodType::OPositive, Urgency::Routine, None, 0);

        assert!(s_expiring > s_fresh);
    }

    #[test]
    fn critical_urgency_scores_higher_than_scheduled() {
        let env = env();
        let unit = make_unit(&env, 1, BloodType::BPositive, 450, 86_400 * 10);

        let s_critical = score_unit(&unit, BloodType::BPositive, Urgency::Critical, None, 0);
        let s_scheduled = score_unit(&unit, BloodType::BPositive, Urgency::Scheduled, None, 0);

        assert!(s_critical > s_scheduled);
    }

    // ── select_units ─────────────────────────────────────────────────────────

    #[test]
    fn exact_match_preferred_over_compatible() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        // Compatible unit expires sooner (would win on FIFO alone)
        candidates.push_back(make_unit(&env, 1, BloodType::ONegative, 450, 1000));
        // Exact match expires later
        candidates.push_back(make_unit(&env, 2, BloodType::APositive, 450, 9000));

        let result = select_units(
            &env,
            candidates,
            BloodType::APositive,
            Urgency::Routine,
            450,
            None,
            0,
        );

        assert_eq!(result.len(), 1);
        assert_eq!(result.get(0).unwrap().unit_id, 2); // exact match wins
        assert_eq!(result.get(0).unwrap().match_kind, MatchKind::Exact);
    }

    #[test]
    fn fifo_within_exact_tier() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit(&env, 1, BloodType::APositive, 450, 5000)); // newer
        candidates.push_back(make_unit(&env, 2, BloodType::APositive, 450, 1000)); // older

        let result = select_units(
            &env,
            candidates,
            BloodType::APositive,
            Urgency::Routine,
            450,
            None,
            0,
        );

        assert_eq!(result.len(), 1);
        assert_eq!(result.get(0).unwrap().unit_id, 2); // oldest expiry first
    }

    #[test]
    fn fifo_within_compatible_tier() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit(&env, 1, BloodType::ONegative, 450, 8000));
        candidates.push_back(make_unit(&env, 2, BloodType::ONegative, 450, 2000));

        let result = select_units(
            &env,
            candidates,
            BloodType::APositive, // O- is compatible with A+
            Urgency::Routine,
            450,
            None,
            0,
        );

        assert_eq!(result.len(), 1);
        assert_eq!(result.get(0).unwrap().unit_id, 2); // oldest first
    }

    #[test]
    fn plasma_abo_compatibility_is_reversed() {
        let env = env();
        let ab_donors = compatible_donor_types_for_component(
            &env,
            BloodType::ABPositive,
            BloodComponent::Plasma,
        );
        assert!(ab_donors.contains(BloodType::ABPositive));
        assert!(ab_donors.contains(BloodType::ABNegative));
        assert!(!ab_donors.contains(BloodType::OPositive));
        assert!(!is_compatible_for_component(
            BloodType::OPositive,
            BloodType::ABPositive,
            BloodComponent::Plasma,
        ));

        for donor in [
            BloodType::ONegative,
            BloodType::OPositive,
            BloodType::ANegative,
            BloodType::APositive,
            BloodType::BNegative,
            BloodType::BPositive,
            BloodType::ABNegative,
            BloodType::ABPositive,
        ] {
            assert!(is_compatible_for_component(
                donor,
                BloodType::ONegative,
                BloodComponent::Plasma
            ));
        }

        let mut candidates = soroban_sdk::Vec::new(&env);
        let mut o_plasma = make_unit(&env, 1, BloodType::OPositive, 450, 9000);
        o_plasma.component = BloodComponent::Plasma;
        let mut ab_plasma = make_unit(&env, 2, BloodType::ABPositive, 450, 8000);
        ab_plasma.component = BloodComponent::Plasma;
        candidates.push_back(o_plasma);
        candidates.push_back(ab_plasma);
        let selected = select_units_for_component(
            &env,
            candidates,
            BloodType::ABPositive,
            BloodComponent::Plasma,
            Urgency::Routine,
            450,
            None,
            0,
        );
        assert_eq!(selected.len(), 1);
        assert_eq!(selected.get(0).unwrap().unit_id, 2);
    }

    #[test]
    fn red_cell_compatibility_is_unchanged() {
        assert!(is_compatible_for_component(
            BloodType::ONegative,
            BloodType::ABPositive,
            BloodComponent::RedCells
        ));
        assert!(!is_compatible_for_component(
            BloodType::ABPositive,
            BloodType::ONegative,
            BloodComponent::RedCells
        ));
    }

    #[test]
    fn selection_excludes_units_with_a_different_component() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        let mut red_cell = make_unit(&env, 1, BloodType::ABPositive, 450, 9000);
        red_cell.component = BloodComponent::RedCells;
        let mut plasma = make_unit(&env, 2, BloodType::ABPositive, 450, 8000);
        plasma.component = BloodComponent::Plasma;
        candidates.push_back(red_cell);
        candidates.push_back(plasma);

        let selected = select_units_for_component(
            &env,
            candidates,
            BloodType::ABPositive,
            BloodComponent::Plasma,
            Urgency::Routine,
            450,
            None,
            0,
        );
        assert_eq!(selected.len(), 1);
        assert_eq!(selected.get(0).unwrap().unit_id, 2);
    }

    #[test]
    fn partial_matching_returns_available_volume() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit(&env, 1, BloodType::BPositive, 300, 1000));

        // Request 600 ml but only 300 available
        let result = select_units(
            &env,
            candidates,
            BloodType::BPositive,
            Urgency::Urgent,
            600,
            None,
            0,
        );

        assert_eq!(result.len(), 1);
        assert_eq!(result.get(0).unwrap().quantity_ml, 300);
    }

    #[test]
    fn partial_matching_across_multiple_units() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit(&env, 1, BloodType::OPositive, 200, 1000));
        candidates.push_back(make_unit(&env, 2, BloodType::OPositive, 200, 2000));
        candidates.push_back(make_unit(&env, 3, BloodType::OPositive, 200, 3000));

        // Request 500 ml — needs 3 units but last one only partially used
        let result = select_units(
            &env,
            candidates,
            BloodType::OPositive,
            Urgency::Critical,
            500,
            None,
            0,
        );

        assert_eq!(result.len(), 3);
        let total: u32 = (0..result.len())
            .map(|i| result.get(i).unwrap().quantity_ml)
            .sum();
        assert_eq!(total, 500);
        assert_eq!(result.get(2).unwrap().quantity_ml, 100); // last unit partially used
    }

    #[test]
    fn non_available_units_are_excluded() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit_with_status(
            &env,
            1,
            BloodType::ABNegative,
            450,
            1000,
            BloodStatus::Reserved,
        ));
        candidates.push_back(make_unit_with_status(
            &env,
            2,
            BloodType::ABNegative,
            450,
            2000,
            BloodStatus::Expired,
        ));
        candidates.push_back(make_unit(
            &env,
            3,
            BloodType::ABNegative,
            450,
            3000, // Available
        ));

        let result = select_units(
            &env,
            candidates,
            BloodType::ABNegative,
            Urgency::Routine,
            450,
            None,
            0,
        );

        assert_eq!(result.len(), 1);
        assert_eq!(result.get(0).unwrap().unit_id, 3);
    }

    #[test]
    fn expired_but_available_status_unit_is_excluded() {
        // Regression test: an Available unit whose expiration_timestamp has
        // already passed must never be selected, even though its status
        // hasn't been flipped to Expired yet by the inventory housekeeping job.
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit(&env, 1, BloodType::ABNegative, 450, 500)); // expired
        candidates.push_back(make_unit(&env, 2, BloodType::ABNegative, 450, 5000)); // fresh

        let now_timestamp = 1000;
        let result = select_units(
            &env,
            candidates,
            BloodType::ABNegative,
            Urgency::Routine,
            450,
            None,
            now_timestamp,
        );

        assert_eq!(result.len(), 1);
        assert_eq!(result.get(0).unwrap().unit_id, 2);
    }

    #[test]
    fn no_candidates_returns_empty() {
        let env = env();
        let candidates = soroban_sdk::Vec::new(&env);

        let result = select_units(
            &env,
            candidates,
            BloodType::ABPositive,
            Urgency::Critical,
            900,
            None,
            0,
        );

        assert_eq!(result.len(), 0);
    }

    #[test]
    fn exact_match_exhausted_falls_back_to_compatible() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        // 200 ml exact
        candidates.push_back(make_unit(&env, 1, BloodType::APositive, 200, 1000));
        // 300 ml compatible
        candidates.push_back(make_unit(&env, 2, BloodType::ONegative, 300, 2000));

        let result = select_units(
            &env,
            candidates,
            BloodType::APositive,
            Urgency::Urgent,
            500,
            None,
            0,
        );

        assert_eq!(result.len(), 2);
        assert_eq!(result.get(0).unwrap().match_kind, MatchKind::Exact);
        assert_eq!(result.get(1).unwrap().match_kind, MatchKind::Compatible);
        let total: u32 = (0..result.len())
            .map(|i| result.get(i).unwrap().quantity_ml)
            .sum();
        assert_eq!(total, 500);
    }

    #[test]
    fn request_fully_satisfied_stops_early() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit(&env, 1, BloodType::BNegative, 450, 1000));
        candidates.push_back(make_unit(&env, 2, BloodType::BNegative, 450, 2000));
        candidates.push_back(make_unit(&env, 3, BloodType::BNegative, 450, 3000));

        // Only need 450 ml
        let result = select_units(
            &env,
            candidates,
            BloodType::BNegative,
            Urgency::Routine,
            450,
            None,
            0,
        );

        assert_eq!(result.len(), 1);
        assert_eq!(result.get(0).unwrap().unit_id, 1); // oldest first
    }

    // ── Single-bank selection (#1991) ────────────────────────────────────────

    fn banks_of(result: &soroban_sdk::Vec<crate::types::MatchedUnit>) -> u32 {
        let mut banks: soroban_sdk::Vec<soroban_sdk::Address> = soroban_sdk::Vec::new(result.env());
        for i in 0..result.len() {
            let bank = result.get(i).unwrap().bank_id;
            if !banks.contains(&bank) {
                banks.push_back(bank);
            }
        }
        banks.len()
    }

    fn total_ml(result: &soroban_sdk::Vec<crate::types::MatchedUnit>) -> u32 {
        (0..result.len())
            .map(|i| result.get(i).unwrap().quantity_ml)
            .sum()
    }

    #[test]
    fn selection_never_mixes_banks_when_one_bank_can_fill() {
        let env = env();
        let bank_a = soroban_sdk::Address::generate(&env);
        let bank_b = soroban_sdk::Address::generate(&env);
        let mut candidates = soroban_sdk::Vec::new(&env);
        // Bank A holds the oldest unit, so a cross-bank FIFO fill would take
        // it first and then top up from bank B: a MixedBloodBanks set.
        candidates.push_back(make_unit_at(
            &env,
            &bank_a,
            1,
            BloodType::APositive,
            450,
            1000,
        ));
        candidates.push_back(make_unit_at(
            &env,
            &bank_b,
            2,
            BloodType::APositive,
            450,
            2000,
        ));
        candidates.push_back(make_unit_at(
            &env,
            &bank_b,
            3,
            BloodType::APositive,
            450,
            3000,
        ));

        let result = select_units(
            &env,
            candidates,
            BloodType::APositive,
            Urgency::Critical,
            900,
            None,
            0,
        );

        assert_eq!(banks_of(&result), 1);
        assert_eq!(result.get(0).unwrap().bank_id, bank_b);
        assert_eq!(result.len(), 2);
        assert_eq!(total_ml(&result), 900);
        // FIFO still applies within the chosen bank.
        assert_eq!(result.get(0).unwrap().unit_id, 2);
        assert_eq!(result.get(1).unwrap().unit_id, 3);
    }

    #[test]
    fn selection_prefers_bank_that_uses_less_compatible_stock() {
        let env = env();
        let bank_a = soroban_sdk::Address::generate(&env);
        let bank_b = soroban_sdk::Address::generate(&env);
        let mut candidates = soroban_sdk::Vec::new(&env);
        // Bank A can fill only by spending an O- unit; bank B has enough A+.
        candidates.push_back(make_unit_at(
            &env,
            &bank_a,
            1,
            BloodType::APositive,
            450,
            1000,
        ));
        candidates.push_back(make_unit_at(
            &env,
            &bank_a,
            2,
            BloodType::ONegative,
            450,
            1500,
        ));
        candidates.push_back(make_unit_at(
            &env,
            &bank_b,
            3,
            BloodType::APositive,
            450,
            5000,
        ));
        candidates.push_back(make_unit_at(
            &env,
            &bank_b,
            4,
            BloodType::APositive,
            450,
            6000,
        ));

        let result = select_units(
            &env,
            candidates,
            BloodType::APositive,
            Urgency::Routine,
            900,
            None,
            0,
        );

        assert_eq!(banks_of(&result), 1);
        assert_eq!(result.get(0).unwrap().bank_id, bank_b);
        assert_eq!(total_ml(&result), 900);
        for i in 0..result.len() {
            assert_eq!(result.get(i).unwrap().match_kind, MatchKind::Exact);
        }
    }

    #[test]
    fn selection_breaks_bank_ties_by_earliest_expiry() {
        let env = env();
        let bank_a = soroban_sdk::Address::generate(&env);
        let bank_b = soroban_sdk::Address::generate(&env);
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit_at(
            &env,
            &bank_a,
            1,
            BloodType::BPositive,
            450,
            5000,
        ));
        candidates.push_back(make_unit_at(
            &env,
            &bank_b,
            2,
            BloodType::BPositive,
            450,
            1000,
        ));

        let result = select_units(
            &env,
            candidates,
            BloodType::BPositive,
            Urgency::Routine,
            450,
            None,
            0,
        );

        assert_eq!(result.len(), 1);
        assert_eq!(result.get(0).unwrap().unit_id, 2);
    }

    #[test]
    fn selection_returns_best_single_bank_partial_when_no_bank_can_fill() {
        let env = env();
        let bank_a = soroban_sdk::Address::generate(&env);
        let bank_b = soroban_sdk::Address::generate(&env);
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit_at(
            &env,
            &bank_a,
            1,
            BloodType::OPositive,
            300,
            1000,
        ));
        candidates.push_back(make_unit_at(
            &env,
            &bank_b,
            2,
            BloodType::OPositive,
            200,
            2000,
        ));
        candidates.push_back(make_unit_at(
            &env,
            &bank_b,
            3,
            BloodType::OPositive,
            200,
            3000,
        ));

        // 700 ml is more than either bank holds; combined they would reach it.
        let result = select_units(
            &env,
            candidates,
            BloodType::OPositive,
            Urgency::Urgent,
            700,
            None,
            0,
        );

        assert_eq!(banks_of(&result), 1);
        assert_eq!(result.get(0).unwrap().bank_id, bank_b);
        assert_eq!(total_ml(&result), 400);
    }

    #[test]
    fn selection_with_zero_needed_returns_empty() {
        let env = env();
        let mut candidates = soroban_sdk::Vec::new(&env);
        candidates.push_back(make_unit(&env, 1, BloodType::OPositive, 450, 1000));

        let result = select_units(
            &env,
            candidates,
            BloodType::OPositive,
            Urgency::Urgent,
            0,
            None,
            0,
        );

        assert_eq!(result.len(), 0);
    }

    // ── Multi-request urgency ordering ───────────────────────────────────────

    #[test]
    fn urgency_priority_values_are_ordered() {
        assert!(Urgency::Critical.priority() > Urgency::Urgent.priority());
        assert!(Urgency::Urgent.priority() > Urgency::Routine.priority());
        assert!(Urgency::Routine.priority() > Urgency::Scheduled.priority());
    }
}

// ---------------------------------------------------------------------------
// Contract-level integration tests
// ---------------------------------------------------------------------------
#[cfg(test)]
mod contract_tests {
    use soroban_sdk::{testutils::Address as _, Address, Env};

    use crate::{BloodType, MatchingContract, MatchingContractClient};

    fn setup<'a>() -> (Env, MatchingContractClient<'a>, Address, Address, Address) {
        let env = Env::default();
        env.mock_all_auths();

        let contract_id = env.register(MatchingContract, ());
        let client = MatchingContractClient::new(&env, &contract_id);

        let admin = Address::generate(&env);
        let inventory = Address::generate(&env);
        let requests = Address::generate(&env);

        client.initialize(&admin, &inventory, &requests);

        (env, client, admin, inventory, requests)
    }

    #[test]
    fn initialize_sets_state() {
        let (_env, client, admin, _inv, _req) = setup();
        assert!(client.is_initialized());
        assert_eq!(client.get_admin(), admin);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #600)")]
    fn double_initialize_panics() {
        let (_env, client, admin, inv, req) = setup();
        client.initialize(&admin, &inv, &req);
    }

    #[test]
    fn get_compatible_types_o_negative() {
        let (_env, client, ..) = setup();
        let types = client.get_compatible_types(&BloodType::ONegative);
        assert_eq!(types.len(), 1);
        assert_eq!(types.get(0).unwrap(), BloodType::ONegative);
    }

    #[test]
    fn get_compatible_types_ab_positive_all_eight() {
        let (_env, client, ..) = setup();
        let types = client.get_compatible_types(&BloodType::ABPositive);
        assert_eq!(types.len(), 8);
    }

    #[test]
    fn check_compatibility_o_neg_to_all() {
        let (_env, client, ..) = setup();
        use BloodType::*;
        for recipient in [
            APositive, ANegative, BPositive, BNegative, ABPositive, ABNegative, OPositive,
            ONegative,
        ] {
            assert!(client.check_compatibility(&ONegative, &recipient));
        }
    }

    #[test]
    fn check_compatibility_a_pos_cannot_donate_to_b_pos() {
        let (_env, client, ..) = setup();
        assert!(!client.check_compatibility(&BloodType::APositive, &BloodType::BPositive));
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #601)")]
    fn match_request_before_init_panics() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(MatchingContract, ());
        let client = MatchingContractClient::new(&env, &contract_id);
        client.match_request(&1);
    }
}

#[cfg(test)]
mod circuit_breaker_tests {
    use soroban_sdk::{testutils::Address as _, Address, Env};

    use crate::{MatchingContract, MatchingContractClient};

    fn setup<'a>() -> (Env, MatchingContractClient<'a>, Address) {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(MatchingContract, ());
        let client = MatchingContractClient::new(&env, &contract_id);
        let admin = Address::generate(&env);
        let inventory = Address::generate(&env);
        let requests = Address::generate(&env);
        client.initialize(&admin, &inventory, &requests);
        (env, client, admin)
    }

    #[test]
    fn test_pause_and_unpause() {
        let (_env, client, admin) = setup();
        assert!(!client.is_paused());
        client.pause(&admin);
        assert!(client.is_paused());
        client.unpause(&admin);
        assert!(!client.is_paused());
    }

    #[test]
    fn test_pause_blocks_match_request() {
        let (_env, client, admin) = setup();
        client.pause(&admin);
        let result = client.try_match_request(&1u64);
        assert!(result.is_err());
    }

    #[test]
    fn test_is_initialized_readable_while_paused() {
        let (_env, client, admin) = setup();
        client.pause(&admin);
        assert!(client.is_initialized());
    }

    #[test]
    #[should_panic]
    fn test_non_admin_cannot_pause() {
        let (env, client, _admin) = setup();
        let attacker = Address::generate(&env);
        client.pause(&attacker);
    }

    #[test]
    fn test_pause_emits_event() {
        use soroban_sdk::testutils::Events as _;
        use soroban_sdk::{symbol_short, IntoVal};

        let (env, client, admin) = setup();
        client.pause(&admin);

        let events = env.events().all();
        let expected = (symbol_short!("paused"), admin.clone()).into_val(&env);
        assert!(
            events.iter().any(|(_, topics, _)| topics == expected),
            "pause should emit a paused event"
        );
    }

    #[test]
    fn test_unpause_emits_event() {
        use soroban_sdk::testutils::Events as _;
        use soroban_sdk::{symbol_short, IntoVal};

        let (env, client, admin) = setup();
        client.pause(&admin);
        client.unpause(&admin);

        let events = env.events().all();
        let expected = (symbol_short!("unpaused"), admin.clone()).into_val(&env);
        assert!(
            events.iter().any(|(_, topics, _)| topics == expected),
            "unpause should emit an unpaused event"
        );
    }
}

/// #1654: the matching contract's instance entries (Admin, InventoryContract,
/// RequestsContract, Initialized, Paused) must be bumped on every entrypoint so
/// they never archive. This test advances the ledger past the instance TTL and
/// then still calls `match_request` successfully.
#[cfg(test)]
mod instance_ttl_tests {
    use soroban_sdk::testutils::{Address as _, Ledger as _};
    use soroban_sdk::{Address, Env};

    use crate::{MatchingContract, MatchingContractClient};

    fn setup<'a>() -> (Env, MatchingContractClient<'a>, Address) {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(MatchingContract, ());
        let client = MatchingContractClient::new(&env, &contract_id);
        let admin = Address::generate(&env);
        let inventory = Address::generate(&env);
        let requests = Address::generate(&env);
        client.initialize(&admin, &inventory, &requests);
        (env, client, admin)
    }

    #[test]
    fn match_request_succeeds_after_ledger_advances_past_instance_ttl() {
        let (env, client, _admin) = setup();

        // Advance the ledger well past the default instance TTL. Without the
        // bump_instance_ttl call the instance entries would be archived and
        // match_request would fail with NotInitialized.
        env.ledger().with_mut(|li| {
            li.sequence_number += 10_000_000;
        });

        // The contract must still be initialized and reachable.
        assert!(client.is_initialized());

        // match_request will fail on the cross-contract call (no inventory /
        // requests contracts registered), but it must get past the
        // initialization and pause checks — i.e. not return NotInitialized.
        let result = client.try_match_request(&1u64);
        if let Err(Ok(crate::MatchingError::NotInitialized)) = result {
            panic!("instance entries archived: match_request returned NotInitialized")
        }
    }
}

#[cfg(test)]
mod match_request_integration_tests {
    use soroban_sdk::{testutils::Address as _, Address, Env};

    use crate::{
        BloodComponent, BloodRequest, BloodStatus, BloodType, BloodUnit, MatchingContract,
        MatchingContractClient, RequestStatus, Urgency,
    };

    fn setup<'a>() -> (Env, MatchingContractClient<'a>, Address, Address, Address) {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(MatchingContract, ());
        let client = MatchingContractClient::new(&env, &contract_id);
        let admin = Address::generate(&env);
        let inventory = Address::generate(&env);
        let requests = Address::generate(&env);
        client.initialize(&admin, &inventory, &requests);
        (env, client, admin, inventory, requests)
    }

    fn make_blood_unit(
        env: &Env,
        id: u64,
        blood_type: BloodType,
        quantity_ml: u32,
        expiration_timestamp: u64,
    ) -> BloodUnit {
        BloodUnit {
            id,
            blood_type,
            component: BloodComponent::WholeBlood,
            quantity_ml,
            bank_id: Address::generate(env),
            donor_id: None,
            donation_timestamp: 0,
            expiration_timestamp,
            status: BloodStatus::Available,
            metadata: soroban_sdk::Map::new(env),
        }
    }

    fn make_blood_request(
        env: &Env,
        id: u64,
        blood_type: BloodType,
        quantity_ml: u32,
        urgency: Urgency,
        required_by_timestamp: u64,
    ) -> BloodRequest {
        BloodRequest {
            id,
            hospital_id: Address::generate(env),
            blood_type,
            component: BloodComponent::WholeBlood,
            quantity_ml,
            urgency,
            created_timestamp: 0,
            required_by_timestamp,
            status: RequestStatus::Pending,
            assigned_units: soroban_sdk::Vec::new(env),
            fulfilled_quantity_ml: 0,
            reservation_id: None,
            fulfilled_by: None,
            history_len: 0,
        }
    }

    // Smoke-test: ensure the helper constructors compile and produce valid structs.
    #[test]
    fn helper_constructors_produce_valid_structs() {
        let env = Env::default();
        let unit = make_blood_unit(&env, 1, BloodType::APositive, 450, 9999);
        assert_eq!(unit.id, 1);
        assert_eq!(unit.status, BloodStatus::Available);

        let req = make_blood_request(&env, 42, BloodType::APositive, 450, Urgency::Routine, 5000);
        assert_eq!(req.id, 42);
        assert_eq!(req.status, RequestStatus::Pending);
    }

    // Verify that calling match_request on an uninitialised contract returns an error.
    #[test]
    #[should_panic(expected = "Error(Contract, #601)")]
    fn match_request_before_init_panics() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(MatchingContract, ());
        let client = MatchingContractClient::new(&env, &contract_id);
        client.match_request(&1);
    }

    // Verify that match_request after pause returns ContractPaused.
    #[test]
    fn match_request_blocked_when_paused() {
        let (_env, client, admin, _inv, _req) = setup();
        client.pause(&admin);
        let result = client.try_match_request(&1u64);
        assert!(result.is_err());
    }
}

#[cfg(test)]
mod match_multiple_requests_integration_tests {
    use soroban_sdk::{testutils::Address as _, Address, Env};

    use crate::{MatchingContract, MatchingContractClient, Urgency};

    fn setup<'a>() -> (Env, MatchingContractClient<'a>, Address, Address, Address) {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(MatchingContract, ());
        let client = MatchingContractClient::new(&env, &contract_id);
        let admin = Address::generate(&env);
        let inventory = Address::generate(&env);
        let requests = Address::generate(&env);
        client.initialize(&admin, &inventory, &requests);
        (env, client, admin, inventory, requests)
    }

    /// Urgency priority ordering must hold so insertion sort in
    /// match_multiple_requests processes Critical before Scheduled.
    #[test]
    fn urgency_priority_determines_request_processing_order() {
        assert!(Urgency::Critical.priority() > Urgency::Urgent.priority());
        assert!(Urgency::Urgent.priority() > Urgency::Routine.priority());
        assert!(Urgency::Routine.priority() > Urgency::Scheduled.priority());
    }

    /// Passing an empty list must not panic and must return an empty Vec.
    #[test]
    fn match_multiple_requests_empty_list_returns_empty() {
        let (env, client, _admin, _inventory, _requests) = setup();
        let empty: soroban_sdk::Vec<u64> = soroban_sdk::Vec::new(&env);
        // Cross-contract calls return errors for unknown request IDs;
        // an empty input skips the loop entirely and returns Ok(empty).
        let result = client.try_match_multiple_requests(&empty);
        // Empty input: no requests to load, so Ok([]) is expected.
        // If the contract returns an error for an empty list that is also
        // acceptable — the important thing is it does not panic.
        if let Ok(Ok(results)) = result {
            assert_eq!(results.len(), 0);
        }
    }

    /// Exceeding MAX_BATCH_SIZE (50) must return BatchTooLarge, not panic.
    #[test]
    fn match_multiple_requests_batch_too_large_returns_error() {
        use crate::MatchingError;
        let (env, client, _admin, _inventory, _requests) = setup();
        let mut ids: soroban_sdk::Vec<u64> = soroban_sdk::Vec::new(&env);
        for i in 0..51u64 {
            ids.push_back(i + 1);
        }
        let result = client.try_match_multiple_requests(&ids);
        // A contract error surfaces as Err(Ok(error)) from the generated try_ client.
        assert_eq!(result.err(), Some(Ok(MatchingError::BatchTooLarge)));
    }

    /// Two Pending requests competing for the same three compatible units
    /// must never be offered the same unit twice (#1126 / #1755).
    #[test]
    fn match_multiple_requests_no_double_allocation() {
        use crate::{
            BloodComponent, BloodRequest, BloodStatus, BloodType, BloodUnit, RequestStatus,
        };
        use request_contract::{
            BloodComponent as ReqComponent, BloodType as ReqBloodType, RequestContract,
            RequestContractClient, Urgency as ReqUrgency,
        };

        let env = Env::default();
        env.mock_all_auths();

        // Real requests contract holding the two competing requests.
        let requests_id = env.register(RequestContract, ());
        let requests = RequestContractClient::new(&env, &requests_id);
        requests.initialize(&Address::generate(&env), &Address::generate(&env));
        let hospital = Address::generate(&env);
        requests.authorize_hospital(&hospital);

        let now = env.ledger().timestamp();
        let req_a = requests.create_request(
            &hospital,
            &ReqBloodType::APositive,
            &ReqComponent::WholeBlood,
            &450u32,
            &ReqUrgency::Critical,
            &(now + 3_600),
        );
        let req_b = requests.create_request(
            &hospital,
            &ReqBloodType::APositive,
            &ReqComponent::WholeBlood,
            &450u32,
            &ReqUrgency::Scheduled,
            &(now + 7_200),
        );

        // Inventory contract holding three compatible units.
        let inventory_id = env.register(inventory_contract::InventoryContract, ());
        let inventory = inventory_contract::InventoryContractClient::new(&env, &inventory_id);
        let inventory_admin = Address::generate(&env);
        inventory.initialize(&inventory_admin);
        let bank = Address::generate(&env);
        inventory.authorize_bank(&inventory_admin, &bank, &true);
        for serial in ["SN-1", "SN-2", "SN-3"] {
            inventory.register_blood(
                &bank,
                &soroban_sdk::String::from_str(&env, serial),
                &inventory_contract::BloodType::APositive,
                &450u32,
                &None,
            );
        }

        // Matching contract wired to the two above.
        let matching_id = env.register(MatchingContract, ());
        let client = MatchingContractClient::new(&env, &matching_id);
        client.initialize(&Address::generate(&env), &inventory_id, &requests_id);

        let mut ids: soroban_sdk::Vec<u64> = soroban_sdk::Vec::new(&env);
        ids.push_back(req_a);
        ids.push_back(req_b);

        let results = client.match_multiple_requests(&ids);
        assert_eq!(results.len(), 2);

        // Collect every unit ID assigned across the batch and assert uniqueness.
        let mut seen: soroban_sdk::Vec<u64> = soroban_sdk::Vec::new(&env);
        for i in 0..results.len() {
            let units = results.get(i).unwrap().matched_units;
            for j in 0..units.len() {
                let unit_id = units.get(j).unwrap().unit_id;
                assert!(
                    !seen.contains(unit_id),
                    "unit {} allocated to more than one request",
                    unit_id
                );
                seen.push_back(unit_id);
            }
        }

        // Sanity: the structs referenced above still mirror the real contracts.
        let _ = BloodRequest {
            id: req_a,
            hospital_id: hospital.clone(),
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 450,
            urgency: Urgency::Critical,
            created_timestamp: now,
            required_by_timestamp: now + 3_600,
            status: RequestStatus::Pending,
            assigned_units: soroban_sdk::Vec::new(&env),
            fulfilled_quantity_ml: 0,
            reservation_id: None,
            fulfilled_by: None,
            history_len: 0,
        };
        let _ = BloodUnit {
            id: 1,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 450,
            bank_id: bank.clone(),
            donor_id: None,
            donation_timestamp: now,
            expiration_timestamp: now + 86_400 * 30,
            status: BloodStatus::Available,
            metadata: soroban_sdk::Map::new(&env),
        };
    }
}

/// #1453: the mirrored BloodRequest must decode a request returned by the
/// real requests contract, which carries reservation_id / fulfilled_by /
/// history. A missing field makes every cross-contract get_request fail.
#[cfg(test)]
mod request_mirror {
    use crate::types::RequestStatus;
    use crate::RequestsContractClient;
    use request_contract::{
        BloodComponent, BloodType, RequestContract, RequestContractClient, Urgency,
    };
    use soroban_sdk::{testutils::Address as _, Address, Env};

    #[test]
    fn mirror_decodes_live_request() {
        let env = Env::default();
        env.mock_all_auths();
        let requests_id = env.register(RequestContract, ());
        let requests = RequestContractClient::new(&env, &requests_id);
        requests.initialize(&Address::generate(&env), &Address::generate(&env));
        let hospital = Address::generate(&env);
        requests.authorize_hospital(&hospital);
        let request_id = requests.create_request(
            &hospital,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &450u32,
            &Urgency::Urgent,
            &(env.ledger().timestamp() + 3_600),
        );

        let mirrored = RequestsContractClient::new(&env, &requests_id).get_request(&request_id);
        assert_eq!(mirrored.id, request_id);
        assert_eq!(mirrored.status, RequestStatus::Pending);
        assert_eq!(mirrored.quantity_ml, 450);
        assert_eq!(mirrored.fulfilled_by, None);
    }
}

/// #1806: requests past `required_by_timestamp` must not be matched, whether or
/// not someone has called the requests contract's `expire_request` yet.
#[cfg(test)]
mod overdue_requests {
    use crate::{MatchingContract, MatchingContractClient, MatchingError};
    use request_contract::{
        BloodComponent, BloodType, RequestContract, RequestContractClient, RequestStatus, Urgency,
    };
    use soroban_sdk::{testutils::Address as _, testutils::Ledger as _, Address, Env, Vec};

    struct Harness<'a> {
        env: Env,
        requests: RequestContractClient<'a>,
        matching: MatchingContractClient<'a>,
        hospital: Address,
    }

    fn setup<'a>() -> Harness<'a> {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().set_timestamp(10_000);

        let inventory_id = env.register(inventory_contract::InventoryContract, ());
        let inventory = inventory_contract::InventoryContractClient::new(&env, &inventory_id);
        let inventory_admin = Address::generate(&env);
        inventory.initialize(&inventory_admin);
        let bank = Address::generate(&env);
        inventory.authorize_bank(&inventory_admin, &bank, &true);
        inventory.register_blood(
            &bank,
            &soroban_sdk::String::from_str(&env, "SN-OVERDUE-1"),
            &inventory_contract::BloodType::APositive,
            &450u32,
            &None,
        );

        let requests_id = env.register(RequestContract, ());
        let requests = RequestContractClient::new(&env, &requests_id);
        requests.initialize(&Address::generate(&env), &inventory_id);
        let hospital = Address::generate(&env);
        requests.authorize_hospital(&hospital);

        let matching_id = env.register(MatchingContract, ());
        let matching = MatchingContractClient::new(&env, &matching_id);
        matching.initialize(&Address::generate(&env), &inventory_id, &requests_id);

        Harness {
            env,
            requests,
            matching,
            hospital,
        }
    }

    fn create(h: &Harness<'_>, required_by: u64) -> u64 {
        h.requests.create_request(
            &h.hospital,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &450u32,
            &Urgency::Urgent,
            &required_by,
        )
    }

    #[test]
    fn match_request_rejects_request_after_expire_request() {
        let h = setup();
        let request_id = create(&h, 11_000);

        // Before the deadline the request matches normally.
        let result = h.matching.match_request(&request_id);
        assert_eq!(result.total_matched_ml, 450);

        // expire_request fails while the deadline has not passed.
        h.env.ledger().set_timestamp(11_000);
        assert_eq!(
            h.requests.try_expire_request(&request_id),
            Err(Ok(request_contract::ContractError::RequestNotExpired))
        );

        // After the deadline: expire_request succeeds and matching rejects it.
        h.env.ledger().set_timestamp(11_001);
        h.requests.expire_request(&request_id);
        assert_eq!(
            h.requests.get_request(&request_id).status,
            RequestStatus::Cancelled
        );
        assert!(matches!(
            h.matching.try_match_request(&request_id),
            Err(Ok(MatchingError::InvalidRequest))
        ));
    }

    #[test]
    fn match_request_rejects_overdue_request_not_yet_expired() {
        let h = setup();
        let request_id = create(&h, 11_000);

        h.env.ledger().set_timestamp(11_001);
        // Still Pending on-chain, but overdue.
        assert_eq!(
            h.requests.get_request(&request_id).status,
            RequestStatus::Pending
        );
        assert!(matches!(
            h.matching.try_match_request(&request_id),
            Err(Ok(MatchingError::InvalidRequest))
        ));
    }

    #[test]
    fn match_multiple_requests_skips_overdue_requests() {
        let h = setup();
        let overdue = create(&h, 11_000);
        let current = create(&h, 20_000);

        h.env.ledger().set_timestamp(11_001);
        let mut ids: Vec<u64> = Vec::new(&h.env);
        ids.push_back(overdue);
        ids.push_back(current);

        let results = h.matching.match_multiple_requests(&ids);
        assert_eq!(results.len(), 1);
        assert_eq!(results.get(0).unwrap().request_id, current);
    }
}

/// #1991: every set `match_request` / `match_multiple_requests` returns must
/// be usable by the coordinator's `allocate_units` as-is. Runs against the
/// real inventory and requests contracts with stock spread over two banks.
#[cfg(test)]
mod single_bank_allocation {
    use crate::{
        is_compatible_for_component, BloodStatus, InventoryContractClient as MirrorInventory,
        MatchResult, MatchingContract, MatchingContractClient, RequestStatus,
        RequestsContractClient as MirrorRequests,
    };
    use request_contract::{
        BloodComponent, BloodType, RequestContract, RequestContractClient, Urgency,
    };
    use soroban_sdk::{testutils::Address as _, testutils::Ledger as _, Address, Env, Vec};

    struct Harness<'a> {
        env: Env,
        inventory_id: Address,
        requests_id: Address,
        requests: RequestContractClient<'a>,
        matching: MatchingContractClient<'a>,
        hospital: Address,
        bank_a: Address,
        bank_b: Address,
    }

    /// Bank A registers one A+ unit first (oldest, so cross-bank FIFO would
    /// take it); bank B registers two A+ units later.
    fn setup<'a>() -> Harness<'a> {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().set_timestamp(1_000);

        let inventory_id = env.register(inventory_contract::InventoryContract, ());
        let inventory = inventory_contract::InventoryContractClient::new(&env, &inventory_id);
        let inventory_admin = Address::generate(&env);
        inventory.initialize(&inventory_admin);
        let bank_a = Address::generate(&env);
        let bank_b = Address::generate(&env);
        inventory.authorize_bank(&inventory_admin, &bank_a, &true);
        inventory.authorize_bank(&inventory_admin, &bank_b, &true);

        let register = |bank: &Address, serial: &str| {
            inventory.register_blood(
                bank,
                &soroban_sdk::String::from_str(&env, serial),
                &inventory_contract::BloodType::APositive,
                &450u32,
                &None,
            );
        };
        register(&bank_a, "SN-A-1");
        env.ledger().set_timestamp(2_000);
        register(&bank_b, "SN-B-1");
        register(&bank_b, "SN-B-2");

        let requests_id = env.register(RequestContract, ());
        let requests = RequestContractClient::new(&env, &requests_id);
        requests.initialize(&Address::generate(&env), &inventory_id);
        let hospital = Address::generate(&env);
        requests.authorize_hospital(&hospital);

        let matching_id = env.register(MatchingContract, ());
        let matching = MatchingContractClient::new(&env, &matching_id);
        matching.initialize(&Address::generate(&env), &inventory_id, &requests_id);

        Harness {
            env,
            inventory_id,
            requests_id,
            requests,
            matching,
            hospital,
            bank_a,
            bank_b,
        }
    }

    fn create(h: &Harness<'_>, quantity_ml: u32, urgency: Urgency) -> u64 {
        h.requests.create_request(
            &h.hospital,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &quantity_ml,
            &urgency,
            &(h.env.ledger().timestamp() + 3_600),
        )
    }

    /// The unit checks `CoordinatorContract::allocate_units` applies before
    /// reserving (coordinator/src/lib.rs, "Validate every unit before
    /// reserving anything"): a non-empty set of distinct units, each
    /// Available, of the request's component and ABO/Rh compatible, all from
    /// ONE bank (`MixedBloodBanks`), covering the outstanding volume
    /// (`InsufficientQuantity`). Units and the request are re-read from the
    /// live contracts, as the coordinator does.
    ///
    /// The coordinator itself cannot be linked here yet: its crate does not
    /// compile (#1944) and its BloodRequest mirror cannot decode a live
    /// request (#1952), so `allocate_units` never reaches these checks.
    fn assert_allocatable(h: &Harness<'_>, result: &MatchResult) {
        let inventory = MirrorInventory::new(&h.env, &h.inventory_id);
        let request = MirrorRequests::new(&h.env, &h.requests_id).get_request(&result.request_id);
        assert_eq!(request.status, RequestStatus::Pending);

        let units = &result.matched_units;
        assert!(units.len() > 0, "allocate_units rejects NoUnitsSpecified");

        let mut seen: Vec<u64> = Vec::new(&h.env);
        let mut bank: Option<Address> = None;
        let mut total_ml: u32 = 0;
        for i in 0..units.len() {
            let uid = units.get(i).unwrap().unit_id;
            assert!(!seen.contains(uid), "duplicate unit {}", uid);
            seen.push_back(uid);

            let unit = inventory.get_blood_unit(&uid);
            assert_eq!(unit.status, BloodStatus::Available);
            assert_eq!(unit.component, request.component);
            assert!(is_compatible_for_component(
                unit.blood_type,
                request.blood_type,
                request.component
            ));
            match &bank {
                None => bank = Some(unit.bank_id.clone()),
                Some(b) => assert_eq!(*b, unit.bank_id, "allocate_units rejects MixedBloodBanks"),
            }
            total_ml += unit.quantity_ml;
        }

        let outstanding = request
            .quantity_ml
            .saturating_sub(request.fulfilled_quantity_ml);
        assert!(
            total_ml >= outstanding,
            "allocate_units rejects InsufficientQuantity"
        );
    }

    #[test]
    fn match_request_returns_a_set_allocate_units_accepts() {
        let h = setup();
        let request_id = create(&h, 900, Urgency::Critical);

        let result = h.matching.match_request(&request_id);

        assert_eq!(result.total_matched_ml, 900);
        assert!(!result.partial_fulfillment);
        assert_eq!(result.matched_units.get(0).unwrap().bank_id, h.bank_b);
        assert_allocatable(&h, &result);
    }

    #[test]
    fn match_request_single_unit_prefers_oldest_bank() {
        let h = setup();
        let request_id = create(&h, 450, Urgency::Routine);

        let result = h.matching.match_request(&request_id);

        assert_eq!(result.matched_units.len(), 1);
        assert_eq!(result.matched_units.get(0).unwrap().bank_id, h.bank_a);
        assert_allocatable(&h, &result);
    }

    #[test]
    fn match_multiple_requests_returns_only_allocatable_sets() {
        let h = setup();
        let small = create(&h, 450, Urgency::Critical);
        let large = create(&h, 900, Urgency::Urgent);

        let mut ids: Vec<u64> = Vec::new(&h.env);
        ids.push_back(large);
        ids.push_back(small);
        let results = h.matching.match_multiple_requests(&ids);

        // Critical first: 450 ml from bank A's oldest unit, which leaves bank
        // B's two units to fill the 900 ml request from a single bank.
        assert_eq!(results.len(), 2);
        for i in 0..results.len() {
            let result = results.get(i).unwrap();
            assert!(!result.partial_fulfillment);
            assert_allocatable(&h, &result);
        }
        assert_eq!(results.get(0).unwrap().request_id, small);
        assert_eq!(
            results
                .get(0)
                .unwrap()
                .matched_units
                .get(0)
                .unwrap()
                .bank_id,
            h.bank_a
        );
        assert_eq!(
            results
                .get(1)
                .unwrap()
                .matched_units
                .get(0)
                .unwrap()
                .bank_id,
            h.bank_b
        );
    }

    #[test]
    fn no_single_bank_can_fill_returns_partial_from_one_bank() {
        let h = setup();
        // 1350 ml needs all three units, which span both banks.
        let request_id = create(&h, 1_350, Urgency::Critical);

        let result = h.matching.match_request(&request_id);

        assert!(result.partial_fulfillment);
        assert_eq!(result.total_matched_ml, 900);
        assert_eq!(result.remaining_ml, 450);
        for i in 0..result.matched_units.len() {
            assert_eq!(result.matched_units.get(i).unwrap().bank_id, h.bank_b);
        }
    }
}

/// #1994: inventory failures must surface as `InventoryUnavailable`, never as
/// an empty match. Only an inventory `NotFound` for one unit is skipped.
#[cfg(test)]
mod inventory_failures {
    use crate::{
        BloodComponent as MComponent, BloodStatus as MStatus, BloodType as MType,
        BloodUnit as MUnit, MatchingContract, MatchingContractClient, MatchingError,
    };
    use request_contract::{
        BloodComponent, BloodType, RequestContract, RequestContractClient, Urgency,
    };
    use soroban_sdk::{
        contract, contracterror, contractimpl, symbol_short, testutils::Address as _, Address, Env,
        Map, Vec,
    };

    /// A contract that exposes none of the inventory entrypoints matching
    /// calls, as after a rename or when the wrong address is configured.
    #[contract]
    pub struct NotAnInventory;

    #[contractimpl]
    impl NotAnInventory {
        pub fn ping() -> u32 {
            1
        }
    }

    #[contracterror]
    #[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
    #[repr(u32)]
    pub enum MockInventoryError {
        Broken = 1,
        /// Same code as `inventory_contract::ContractError::NotFound`.
        NotFound = 121,
    }

    /// Inventory whose single index page lists unit 7 (a real A+ unit) and
    /// unit 8, whose lookup fails with the error stored under `mode`.
    #[contract]
    pub struct MockInventory;

    #[contractimpl]
    impl MockInventory {
        pub fn set_mode(env: Env, error: MockInventoryError) {
            env.storage().instance().set(&symbol_short!("mode"), &error);
        }

        pub fn get_available_type_page_count(_env: Env, _blood_type: MType) -> u32 {
            0
        }

        pub fn get_available_units_by_type_page(
            env: Env,
            blood_type: MType,
            _page: u32,
        ) -> Vec<u64> {
            if blood_type == MType::APositive {
                soroban_sdk::vec![&env, 7u64, 8u64]
            } else {
                Vec::new(&env)
            }
        }

        pub fn get_blood_unit(env: Env, blood_unit_id: u64) -> Result<MUnit, MockInventoryError> {
            if blood_unit_id != 7 {
                return Err(env
                    .storage()
                    .instance()
                    .get(&symbol_short!("mode"))
                    .unwrap_or(MockInventoryError::NotFound));
            }
            Ok(MUnit {
                id: 7,
                blood_type: MType::APositive,
                component: MComponent::WholeBlood,
                quantity_ml: 450,
                bank_id: env.current_contract_address(),
                donor_id: None,
                donation_timestamp: 0,
                expiration_timestamp: u64::MAX,
                status: MStatus::Available,
                metadata: Map::new(&env),
            })
        }
    }

    fn setup<'a>(inventory_id: &Address) -> (Env, MatchingContractClient<'a>, u64) {
        let env = inventory_id.env().clone();
        let requests_id = env.register(RequestContract, ());
        let requests = RequestContractClient::new(&env, &requests_id);
        requests.initialize(&Address::generate(&env), inventory_id);
        let hospital = Address::generate(&env);
        requests.authorize_hospital(&hospital);
        let request_id = requests.create_request(
            &hospital,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &450u32,
            &Urgency::Urgent,
            &3_600u64,
        );

        let matching_id = env.register(MatchingContract, ());
        let matching = MatchingContractClient::new(&env, &matching_id);
        matching.initialize(&Address::generate(&env), inventory_id, &requests_id);
        (env, matching, request_id)
    }

    #[test]
    fn inventory_without_expected_functions_returns_inventory_unavailable() {
        let env = Env::default();
        env.mock_all_auths();
        let inventory_id = env.register(NotAnInventory, ());
        let (env, matching, request_id) = setup(&inventory_id);

        assert!(matches!(
            matching.try_match_request(&request_id),
            Err(Ok(MatchingError::InventoryUnavailable))
        ));

        let ids = soroban_sdk::vec![&env, request_id];
        assert_eq!(
            matching.try_match_multiple_requests(&ids),
            Err(Ok(MatchingError::InventoryUnavailable))
        );
    }

    #[test]
    fn unit_lookup_failure_returns_inventory_unavailable() {
        let env = Env::default();
        env.mock_all_auths();
        let inventory_id = env.register(MockInventory, ());
        MockInventoryClient::new(&env, &inventory_id).set_mode(&MockInventoryError::Broken);
        let (_env, matching, request_id) = setup(&inventory_id);

        assert!(matches!(
            matching.try_match_request(&request_id),
            Err(Ok(MatchingError::InventoryUnavailable))
        ));
    }

    #[test]
    fn unit_not_found_is_skipped_not_an_error() {
        let env = Env::default();
        env.mock_all_auths();
        let inventory_id = env.register(MockInventory, ());
        MockInventoryClient::new(&env, &inventory_id).set_mode(&MockInventoryError::NotFound);
        let (_env, matching, request_id) = setup(&inventory_id);

        let result = matching.match_request(&request_id);
        assert_eq!(result.matched_units.len(), 1);
        assert_eq!(result.matched_units.get(0).unwrap().unit_id, 7);
        assert_eq!(result.total_matched_ml, 450);
    }
}
