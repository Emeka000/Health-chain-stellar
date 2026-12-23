import { RequestUrgency } from '../enums/request-urgency.enum';

export interface TriageFactorSnapshot {
  policyVersion: string;
  urgency: number;
  criticality: number;
  quantity: number;
  time: number;
  scarcity: number;
  inventoryPressure: number;
  emergencyOverride: boolean;
  raw: {
    requestedUnits: number;
    availableUnits: number;
    hoursUntilRequiredBy: number;
    itemPriority: string;
    urgency: RequestUrgency;
  };
}
