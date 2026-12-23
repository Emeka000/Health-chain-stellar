export class RouteDeviationDetectedEvent {
  constructor(
    public readonly incidentId: string,
    public readonly orderId: string,
    public readonly riderId: string,
    public readonly severity: string,
    public readonly deviationDistanceM: number,
    public readonly lastKnownLatitude: number,
    public readonly lastKnownLongitude: number,
    public readonly recommendedAction: string | null,
    /** null when the rule-based detector did not compute a confidence */
    public readonly confidenceScore: number | null,
    public readonly telemetryContext: Record<string, unknown>,
  ) {}
}
