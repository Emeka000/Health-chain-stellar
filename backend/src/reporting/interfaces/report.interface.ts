/**
 * Header metadata rendered on a blood request report export.
 */
export interface BloodRequestReportMetadata {
  title: string;
  hospitalId?: string | null;
  startDate?: Date;
  endDate?: Date;
  generatedBy?: string;
}
