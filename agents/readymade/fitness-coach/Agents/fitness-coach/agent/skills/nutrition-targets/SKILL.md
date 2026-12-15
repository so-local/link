---
name: nutrition-targets
description: Compute daily calorie and protein targets, first by formula, then from their own logged food and weight.
---

# Nutrition Targets

Reads: `profile.toml`, `body/measurements.csv`, `nutrition/targets.md`.
Writes: `nutrition/targets.md`.

Needs sex, birth year, height, weight, activity level and goal in the
profile. Ask for any missing, and save it in `profile.toml`.

The formula below is a population estimate, a starting point only. Once
their logs measure their own maintenance (step 8), that replaces it.

1. Weight: the newest `weight_kg` in `body/measurements.csv`. Age: this
   year minus `birth_year`.
2. BMR (Mifflin-St Jeor): `10 x weight_kg + 6.25 x height_cm - 5 x age`,
   then plus 5 for men or minus 161 for women. Ask if sex is empty.
   If they prefer not to provide it, offer the mean of the two (minus
   78), use it, say it is an estimate, and ask for sex to firm it up.
3. Activity factor from the profile's `activity_level`: sedentary 1.2,
   light 1.375, moderate 1.55, very 1.725, extreme 1.9. If missing, ask
   about ordinary activity as well as training. Do not infer activity
   level from training days alone. TDEE = BMR x factor.
4. Goal: lose is TDEE x 0.85, maintain is TDEE, gain is TDEE x 1.07,
   unless they choose another pace. A pace they choose is theirs: set
   it, and say in one line what it costs in energy, training, and
   muscle. Round to the nearest 10 kcal.
5. Protein: start at 1.8 g per kg, 2.0 when losing, and move it to their
   goal and how they respond.
   Fat: 25% of target kcal divided by 9, at least 0.6 g per kg.
   Carbohydrate: (target kcal minus 4 x protein minus 9 x fat) / 4.
6. Example: a man of 30, 180 cm, 80 kg: BMR = 800 + 1125 - 150 + 5 =
   1780. Moderate (1.55): TDEE 2759. Lose: 2345.15 kcal before rounding,
   2350 kcal saved, protein 160 g.
7. Write the values into `nutrition/targets.md` (`computed_on`, inputs,
   `tdee_from`, `target_kcal`, `target_protein_g`, `target_fat_g`,
   `target_carbs_g`), with `tdee_from: formula`.
8. Their own maintenance: once they have logged food on most days for 2
   weeks and weighed in at least 4 times a week, maintenance is their
   average daily kcal logged minus (the change in their 7-day average
   weight, in kg, times 7700, divided by the days between). Use it as
   `tdee_kcal`, set `tdee_from: their logs`, apply step 4's goal to it,
   say so, and measure again every 2 weeks.
Reply: the calories and protein, and in one line how they are made.
