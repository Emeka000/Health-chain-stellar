# Lifebank Cross-Contract Error Code Registry

This document is the single source of truth for error codes emitted by the Lifebank Soroban contracts. It defines a reserved, non-overlapping numeric range per contract, lists every error variant with its code, name and meaning, and records the rules that keep codes stable across releases.

The backend error mapping (`Error(Contract, #N)` → user-facing message) links to this registry. See [Backend error mapping](#backend-error-mapping).

## Rules

1. **Codes are never renumbered.** Once a code has been released, its numeric value is permanent. Removing a variant leaves its code reserved and unused; it is never reassigned to a different error.
2. **Ranges are reserved per contract.** Each contract owns a contiguous block of codes. A contract must not emit a code outside its own range.
3. **New variants take the next free code in the contract's range.** Do not fill gaps left by removed variants.
4. **Ranges must not overlap.** Adding a new contract requires reserving a fresh, unused range in this document before any code is emitted.
5. **Discriminants are explicit.** Every `#[contracterror]` enum must assign explicit numeric discriminants so that reordering variants cannot silently change codes.
6. **Duplicates are forbidden.** A contract must not declare two variants with the same discriminant. The coordinator previously declared `RequestUpdateFailed` twice with different discriminants; this was resolved by keeping a single `RequestUpdateFailed` variant (see [Coordinator](#coordinator-800899)).

## Reserved ranges

| Contract | Range | Notes |
| --- | --- | --- |
| `inventory` | 100–199 | Blood unit inventory and storage |
| `requests` | 300–399 | Blood request lifecycle |
| `matching` | 500–599 | Donor/request matching |
| `temperature` | 600–699 | Cold-chain temperature monitoring |
| `coordinator` | 800–899 | Cross-contract orchestration |
| `analytics` | 900–999 | Reporting and metrics |
| `payments` | 1000–1099 | Payment and settlement |
| `identity` | 1100–1199 | Identity and verification |
| `reputation` | 1200–1299 | Donor reputation |
| `delivery` | 1300–1399 | Delivery and logistics |

Ranges 0–99, 200–299, 400–499 and 700–799 are intentionally unassigned and reserved for future contracts.

## Inventory (100–199)

| Code | Name | Meaning |
| --- | --- | --- |
| 100 | `Unauthorized` | Caller is not authorized to perform the operation |
| 101 | `NotInitialized` | Contract has not been initialized |
| 102 | `AlreadyInitialized` | Contract has already been initialized |
| 103 | `UnitNotFound` | Referenced blood unit does not exist |
| 104 | `UnitAlreadyExists` | A blood unit with this identifier already exists |
| 105 | `InvalidBloodType` | Blood type is not one of the supported values |
| 106 | `InvalidQuantity` | Quantity is zero or negative |
| 107 | `InsufficientStock` | Requested quantity exceeds available stock |
| 108 | `UnitExpired` | Blood unit is past its expiry date |
| 109 | `InvalidStatus` | Operation is not valid for the unit's current status |
| 110 | `InvalidExpiry` | Expiry timestamp is in the past or otherwise invalid |
| 111 | `StorageFull` | Storage capacity has been reached |
| 112 | `InvalidStorageLocation` | Storage location is unknown or invalid |
| 113 | `UnitReserved` | Unit is reserved and cannot be modified |
| 114 | `UnitQuarantined` | Unit is quarantined and cannot be used |
| 115 | `InvalidDonor` | Donor reference is invalid |
| 116 | `Overflow` | Arithmetic overflow while updating inventory |

## Requests (300–399)

| Code | Name | Meaning |
| --- | --- | --- |
| 300 | `Unauthorized` | Caller is not authorized to perform the operation |
| 301 | `NotInitialized` | Contract has not been initialized |
| 302 | `AlreadyInitialized` | Contract has already been initialized |
| 303 | `RequestNotFound` | Referenced request does not exist |
| 304 | `RequestAlreadyExists` | A request with this identifier already exists |
| 305 | `InvalidBloodType` | Blood type is not one of the supported values |
| 306 | `InvalidQuantity` | Quantity is zero or negative |
| 307 | `InvalidStatus` | Operation is not valid for the request's current status |
| 308 | `InvalidUrgency` | Urgency level is not recognized |
| 309 | `RequestAlreadyFulfilled` | Request has already been fulfilled |
| 310 | `RequestCancelled` | Request has been cancelled |
| 311 | `RequestExpired` | Request has expired |
| 312 | `InvalidRequester` | Requester reference is invalid |
| 313 | `InvalidHospital` | Hospital reference is invalid |
| 314 | `InvalidDeadline` | Deadline is in the past or otherwise invalid |
| 315 | `DuplicateRequest` | An equivalent open request already exists |
| 316 | `Overflow` | Arithmetic overflow while updating requests |

## Matching (500–599)

| Code | Name | Meaning |
| --- | --- | --- |
| 500 | `Unauthorized` | Caller is not authorized to perform the operation |
| 501 | `NotInitialized` | Contract has not been initialized |
| 502 | `AlreadyInitialized` | Contract has already been initialized |
| 503 | `MatchNotFound` | Referenced match does not exist |
| 504 | `MatchAlreadyExists` | A match for this request and donor already exists |
| 505 | `NoCompatibleDonor` | No compatible donor is available |
| 506 | `IncompatibleBloodType` | Donor and recipient blood types are incompatible |
| 507 | `DonorUnavailable` | Donor is unavailable or ineligible |
| 508 | `InvalidStatus` | Operation is not valid for the match's current status |
| 509 | `MatchExpired` | Match has expired |
| 510 | `MatchAlreadyConfirmed` | Match has already been confirmed |
| 511 | `MatchAlreadyCancelled` | Match has already been cancelled |
| 512 | `InvalidScore` | Match score is out of range |
| 513 | `InvalidRequest` | Referenced request is invalid or not open |
| 514 | `Overflow` | Arithmetic overflow while computing matches |

## Temperature (600–699)

| Code | Name | Meaning |
| --- | --- | --- |
| 600 | `Unauthorized` | Caller is not authorized to perform the operation |
| 601 | `NotInitialized` | Contract has not been initialized |
| 602 | `AlreadyInitialized` | Contract has already been initialized |
| 603 | `SensorNotFound` | Referenced sensor does not exist |
| 604 | `SensorAlreadyRegistered` | Sensor is already registered |
| 605 | `InvalidTemperature` | Temperature reading is outside the representable range |
| 606 | `TemperatureOutOfRange` | Reading is outside the allowed cold-chain range |
| 607 | `InvalidTimestamp` | Reading timestamp is invalid or out of order |
| 608 | `InvalidUnit` | Referenced blood unit is invalid |
| 609 | `ThresholdNotConfigured` | Alert thresholds have not been configured |
| 610 | `InvalidThreshold` | Threshold values are invalid (e.g. min ≥ max) |
| 611 | `AlertNotFound` | Referenced alert does not exist |
| 612 | `AlertAlreadyAcknowledged` | Alert has already been acknowledged |
| 613 | `SensorInactive` | Sensor is inactive and cannot report |
| 614 | `Overflow` | Arithmetic overflow while processing readings |

## Coordinator (800–899)

| Code | Name | Meaning |
| --- | --- | --- |
| 800 | `Unauthorized` | Caller is not authorized to perform the operation |
| 801 | `NotInitialized` | Contract has not been initialized |
| 802 | `AlreadyInitialized` | Contract has already been initialized |
| 803 | `ContractNotRegistered` | Target contract has not been registered |
| 804 | `ContractAlreadyRegistered` | Target contract is already registered |
| 805 | `InvalidContractAddress` | Contract address is invalid |
| 806 | `RequestUpdateFailed` | Failed to update the request in the requests contract |
| 807 | `InventoryUpdateFailed` | Failed to update inventory in the inventory contract |
| 808 | `MatchingFailed` | Failed to run matching in the matching contract |
| 809 | `TemperatureCheckFailed` | Failed to check temperature in the temperature contract |
| 810 | `PaymentFailed` | Failed to process payment in the payments contract |
| 811 | `DeliveryFailed` | Failed to schedule delivery in the delivery contract |
| 812 | `InvalidWorkflow` | Workflow definition or step is invalid |
| 813 | `WorkflowNotFound` | Referenced workflow does not exist |
| 814 | `WorkflowAlreadyCompleted` | Workflow has already completed |
| 815 | `WorkflowAborted` | Workflow was aborted |
| 816 | `InvalidStep` | Workflow step is invalid or out of order |
| 817 | `CrossContractCallFailed` | A cross-contract call failed unexpectedly |
| 818 | `InvalidResponse` | A cross-contract call returned an invalid response |
| 819 | `Overflow` | Arithmetic overflow while coordinating |

> **Duplicate discriminant fix.** The coordinator previously declared `RequestUpdateFailed` twice with different discriminants. The duplicate has been removed; `RequestUpdateFailed` is now a single variant at code **806**. Any code that previously referenced the removed duplicate must be updated to 806.

## Analytics (900–999)

| Code | Name | Meaning |
| --- | --- | --- |
| 900 | `Unauthorized` | Caller is not authorized to perform the operation |
| 901 | `NotInitialized` | Contract has not been initialized |
| 902 | `AlreadyInitialized` | Contract has already been initialized |
| 903 | `InvalidPeriod` | Reporting period is invalid (e.g. start ≥ end) |
| 904 | `PeriodTooLarge` | Reporting period exceeds the maximum allowed span |
| 905 | `NoData` | No data is available for the requested period |
| 906 | `MetricNotFound` | Referenced metric does not exist |
| 907 | `InvalidMetric` | Metric definition is invalid |
| 908 | `ReportNotFound` | Referenced report does not exist |
| 909 | `ReportAlreadyGenerated` | Report has already been generated for this period |
| 910 | `InvalidGranularity` | Granularity is not recognized |
| 911 | `Overflow` | Arithmetic overflow while aggregating metrics |

## Payments (1000–1099)

| Code | Name | Meaning |
| --- | --- | --- |
| 1000 | `Unauthorized` | Caller is not authorized to perform the operation |
| 1001 | `NotInitialized` | Contract has not been initialized |
| 1002 | `AlreadyInitialized` | Contract has already been initialized |
| 1003 | `PaymentNotFound` | Referenced payment does not exist |
| 1004 | `PaymentAlreadyExists` | A payment with this identifier already exists |
| 1005 | `InvalidAmount` | Amount is zero, negative or otherwise invalid |
| 1006 | `InsufficientFunds` | Payer has insufficient funds |
| 1007 | `InvalidStatus` | Operation is not valid for the payment's current status |
| 1008 | `PaymentAlreadyCompleted` | Payment has already completed |
| 1009 | `PaymentAlreadyRefunded` | Payment has already been refunded |
| 1010 | `RefundNotAllowed` | Refund is not allowed for this payment |
| 1011 | `InvalidCurrency` | Currency is not supported |
| 1012 | `InvalidPayer` | Payer reference is invalid |
| 1013 | `InvalidPayee` | Payee reference is invalid |
| 1014 | `PaymentExpired` | Payment authorization has expired |
| 1015 | `Overflow` | Arithmetic overflow while processing payment |

## Identity (1100–1199)

| Code | Name | Meaning |
| --- | --- | --- |
| 1100 | `Unauthorized` | Caller is not authorized to perform the operation |
| 1101 | `NotInitialized` | Contract has not been initialized |
| 1102 | `AlreadyInitialized` | Contract has already been initialized |
| 1103 | `IdentityNotFound` | Referenced identity does not exist |
| 1104 | `IdentityAlreadyExists` | Identity is already registered |
| 1105 | `AlreadyVerified` | Identity has already been verified |
| 1106 | `NotVerified` | Identity has not been verified |
| 1107 | `VerificationFailed` | Identity verification failed |
| 1108 | `VerificationExpired` | Identity verification has expired |
| 1109 | `InvalidDocument` | Identity document is invalid |
| 1110 | `DocumentExpired` | Identity document has expired |
| 1111 | `InvalidStatus` | Operation is not valid for the identity's current status |
| 1112 | `IdentitySuspended` | Identity is suspended |
| 1113 | `IdentityRevoked` | Identity has been revoked |
| 1114 | `DuplicateIdentity` | An equivalent identity already exists |
| 1115 | `Overflow` | Arithmetic overflow while processing identity |

## Reputation (1200–1299)

| Code | Name | Meaning |
| --- | --- | --- |
| 1200 | `Unauthorized` | Caller is not authorized to perform the operation |
| 1201 | `NotInitialized` | Contract has not been initialized |
| 1202 | `AlreadyInitialized` | Contract has already been initialized |
| 1203 | `ProfileNotFound` | Referenced reputation profile does not exist |
| 1204 | `ProfileAlreadyExists` | Reputation profile already exists |
| 1205 | `InvalidScore` | Score is outside the allowed range |
| 1206 | `InvalidRating` | Rating value is invalid |
| 1207 | `RatingAlreadySubmitted` | Rating has already been submitted for this event |
| 1208 | `RatingNotAllowed` | Caller is not allowed to submit this rating |
| 1209 | `InvalidEvent` | Referenced reputation event is invalid |
| 1210 | `EventAlreadyRecorded` | Reputation event has already been recorded |
| 1211 | `InsufficientHistory` | Not enough history to compute reputation |
| 1212 | `ProfileSuspended` | Reputation profile is suspended |
| 1213 | `Overflow` | Arithmetic overflow while updating reputation |

## Delivery (1300–1399)

| Code | Name | Meaning |
| --- | --- | --- |
| 1300 | `Unauthorized` | Caller is not authorized to perform the operation |
| 1301 | `NotInitialized` | Contract has not been initialized |
| 1302 | `AlreadyInitialized` | Contract has already been initialized |
| 1303 | `DeliveryNotFound` | Referenced delivery does not exist |
| 1304 | `DeliveryAlreadyExists` | A delivery with this identifier already exists |
| 1305 | `InvalidStatus` | Operation is not valid for the delivery's current status |
| 1306 | `DeliveryAlreadyAssigned` | Delivery has already been assigned to a courier |
| 1307 | `DeliveryAlreadyCompleted` | Delivery has already completed |
| 1308 | `DeliveryCancelled` | Delivery has been cancelled |
| 1309 | `InvalidAddress` | Delivery address is invalid |
| 1310 | `InvalidCourier` | Courier reference is invalid |
| 1311 | `CourierUnavailable` | Courier is unavailable |
| 1312 | `InvalidRoute` | Delivery route is invalid |
| 1313 | `InvalidWindow` | Delivery time window is invalid |
| 1314 | `DeliveryExpired` | Delivery window has expired |
| 1315 | `Overflow` | Arithmetic overflow while scheduling delivery |

## Backend error mapping

The backend maps raw contract errors of the form `Error(Contract, #N)` to user-facing messages using the tables above. The mapping table is keyed by the numeric code and must link back to this document:

- Source of truth: `lifebank-soroban/docs/error-codes.md`
- Lookup key: the numeric discriminant `N` in `Error(Contract, #N)`
- Range check: the backend should validate that `N` falls within the range reserved for the contract that emitted it; a code outside its contract's range indicates a contract bug and should be logged as such.

When a new error variant is added to a contract, update this registry first, then add the corresponding backend message. Never renumber an existing code.