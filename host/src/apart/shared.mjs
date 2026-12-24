// Some rules of the workbench live in the same process as the extensions: which
// forwarded ports are open, and who may use which language model. The other
// hosts hear of them through messages, and tell what their user decided.
import { modelAccess } from '../model-access.mjs';
import { endLease, shareLeases } from '../tunnel-handles.mjs';

/** The side of the workbench. The answer takes the messages of a host. */
export function shareRules(tell) {
  shareLeases(lease => tell({ type: 'endLease', lease }));
  modelAccess.share({
    changed: (vendor, models) => tell({ type: 'models', vendor, models }),
  });
  return ({ from, id, allowed }) => modelAccess.decide(from, id, allowed);
}

/** The side of an extension host that is not the first one. */
export function followRules(post, messages) {
  const vendors = new Map();
  modelAccess.share({ decided: (from, id, allowed) => post({ type: 'decision', from, id, allowed }) });
  return ({ type, lease, vendor, models }) => {
    if (type === 'endLease') endLease(lease);
    if (type !== 'models') return;
    const next = new Map(models);
    modelAccess.update({ vendor, models: vendors.get(vendor) ?? new Map() }, next, messages());
    vendors.set(vendor, next);
  };
}
