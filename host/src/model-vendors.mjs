// Both participants in the Code - OSS RPC connection share one Node process.
// Check ownership before the host can replace even the local token counter.
const owners = new Map();

export function ownsModelVendor(vendor, id) {
  return owners.get(vendor) === id.toLowerCase();
}

export function indexModelVendors(extensions) {
  owners.clear();
  // Only explicitly loaded, enabled user extensions can contribute vendors.
  // The provider RPC identifies a vendor, while its model metadata identifies
  // the actual extension. Require both to match the contribution.
  for (const extension of extensions) {
    if (extension.isBuiltin) continue;
    const entries = extension.contributes?.languageModelChatProviders;
    for (const contribution of Array.isArray(entries) ? entries : [entries]) {
      const vendor = contribution?.vendor;
      if (typeof vendor !== 'string' || !vendor.trim() || vendor.includes('/') || owners.has(vendor)) continue;
      owners.set(vendor, extension.identifier.value.toLowerCase());
    }
  }
  return owners;
}
