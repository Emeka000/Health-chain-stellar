/**
 * Multipart form fields accompanying the `image` file on
 * `POST /delivery-proofs/:orderId/upload`.
 *
 * The photo itself is validated by UploadValidationService. No extra text
 * fields are consumed yet; `forbidNonWhitelisted` rejects any that are sent.
 */
export class UploadPhotoDto {}
