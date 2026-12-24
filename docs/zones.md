# Training zones

Harrier numbers zones from 1 at the bottom in every system, so Z3 is
always the third zone up. Where a system numbers or names its zones
otherwise, the zone's name keeps the original in brackets, such as
"Z3 Aerobic, up to AeT (UA 2)". An activity without a workout zone
suggests one in this numbering, named after the zone set in effect: the
highest zone holding at least 20 % of its time in zones, counting the time
above it.

A zone starts at a rule, which moves with the thresholds it names, or at
a fixed value. Rules are a percentage of:

- a threshold: LTHR, AeT HR, max HR, resting HR, FTP, CP, AeT power,
  threshold pace or AeT pace (paces as speeds, so a higher percentage is
  faster);
- heart rate reserve (HRR): resting HR + p × (max HR − resting HR);
- CP30: the CP model's power for 30 minutes, CP + W′ / 1800 s, which is
  close to the anaerobic threshold (CP itself is the power for ever).

Every system below is a template: start from it, change the percentages,
switch a zone to another rule, or replace the rules with fixed values.
The first zone always starts at 0, so all time counts.

## Translation

### Uphill Athlete

From the aerobic threshold (AeT, found with the HR drift test) and the
anaerobic threshold (AnT: LTHR for heart rate, FTP or CP30 for power,
threshold pace for pace). Power and pace use the same percentages as
heart rate.

| Harrier | Uphill Athlete | Starts at |
| --- | --- | --- |
| Z1 | Recovery | 0 |
| Z2 | Zone 1 | AeT − 20 % |
| Z3 | Zone 2 | AeT − 10 % |
| Z4 | Zone 3 | AeT |
| Z5 | Zone 4 | AnT |

Uphill Athlete's "Zone 2", the aerobic zone up to AeT, is Z3 here.

### 80/20

| Harrier | 80/20 | HR, % LTHR | Run pace, % threshold speed | Bike power, % FTP | Run power, % rFTP | Swim pace, % threshold speed |
| --- | --- | --- | --- | --- | --- | --- |
| Z1 | 1 | 0 (72) | 0 (60) | 0 (50) | 0 (50) | 0 (75) |
| Z2 | 2 | 81 | 76 | 70 | 76 | 84 |
| Z3 | X | 90 | 87 | 83 | 88 | 91 |
| Z4 | 3 | 95 | 93 | 91 | 94 | 96 |
| Z5 | Y | 100 | 100 | 100 | 100 | 100 |
| Z6 | 4 | 102 | 102 | 102 | 103 | 102 |
| Z7 | 5 | 105 | 115 | 110 | 120 | 106 |

80/20's zone 1 starts at the value in brackets; Harrier counts everything
below it in Z1 too.

### Friel

| Harrier | Friel | Run HR, % LTHR | Bike HR, % LTHR | Run pace, % threshold speed |
| --- | --- | --- | --- | --- |
| Z1 | 1 | 0 | 0 | 0 |
| Z2 | 2 | 85 | 81 | 78 |
| Z3 | 3 | 90 | 90 | 88 |
| Z4 | 4 | 95 | 94 | 95 |
| Z5 | 5a | 100 | 100 | 101 |
| Z6 | 5b | 103 | 103 | 104 |
| Z7 | 5c | 106 | 106 | 111 |

Friel gives pace zones as percentages of threshold pace *time*;
TrainingPeaks' speed equivalents are used. The 5-zone pace template
merges 5a–5c.

### Coggan

| Harrier | Level | Bike power, % FTP | HR, % LTHR |
| --- | --- | --- | --- |
| Z1 | 1 Active recovery | 0 | 0 |
| Z2 | 2 Endurance | 56 | 69 |
| Z3 | 3 Tempo | 76 | 84 |
| Z4 | 4 Lactate threshold | 91 | 95 |
| Z5 | 5 VO2max | 106 | 106 |
| Z6 | 6 Anaerobic capacity | 121 | |
| Z7 | 7 Neuromuscular | 151 | |

The 5-zone CP template (55, 75, 90, 105 % of CP) merges levels 5–7.

### Others

- **Stryd** run power, % CP: 0, 80, 90, 100, 115 (Easy, Moderate,
  Threshold, Interval, Repetition), checked against Stryd's guidance in
  December 2026. Stryd starts Easy at 65 % and ends Repetition near
  130 %; Harrier counts power below and above those in Z1 and Z5, as its
  zones cover every value.
- **Karvonen** (heart rate reserve) and **% max HR**: five zones from 0,
  60, 70, 80 and 90 %.

## Sources

- Joe Friel, [Quick guide to setting zones](https://www.trainingpeaks.com/learn/articles/joe-friel-s-quick-guide-to-setting-zones/).
- 80/20 Endurance, [zone calculator](https://www.8020endurance.com/80-20-zone-calculator/).
- Uphill Athlete, [training zones](https://uphillathlete.com/aerobic-training/uphill-athlete-training-zones-heart-rate-calculator/),
  [aerobic and anaerobic threshold self-assessment](https://uphillathlete.com/aerobic-training/aerobic-anaerobic-threshold-self-assessment/),
  [heart rate drift](https://uphillathlete.com/aerobic-training/heart-rate-drift/) and
  [DIY anaerobic threshold test](https://uphillathlete.com/aerobic-training/diy-anaerobic-test/).
- Allen and Coggan, *Training and Racing with a Power Meter*.
