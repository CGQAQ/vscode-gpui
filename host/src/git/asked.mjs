// What the window and the extension with the API of Git tell each other. That
// extension runs next to the folder, on this computer or on another one.

// Questions of the window about what other extensions have registered.
const answers = {
  credentials: ({ providers }, { address }) => providers.credentials(address),
  pickSource: ({ providers }) => providers.pickSource(),
  publish: ({ providers }, { publisher }, repository) => providers.publish(repository, publisher),
  afterCommit: ({ providers }, { command }, repository) => providers.runAfterCommit(repository, command),
  pushFailed: ({ providers }, error, repository) => providers.pushFailed(repository, error),
  avatars: ({ providers }, question, repository) => providers.avatars(repository, question),
  commitDetails: ({ providers }, question, repository) => providers.commitDetails(repository, question),
};

export async function answer(model, { what, root, ...question }, log) {
  try {
    const repository = model?.get(root);
    if (model && (root === undefined || repository)) return await answers[what](model, question, repository);
  } catch (error) {
    log(`[git] ${what}: ${error?.message ?? error}`);
  }
}

/** Somebody has done something with a repository in the window. */
export function tell(model, { root, did, published }) {
  const repository = model?.get(root);
  if (!repository) return;
  if (did) repository.did(did);
  if (published) model.providers.published(repository, published);
}

/** Says what the window can ask for, whenever that is news. */
export function createOffers(send) {
  let offered;
  return offer => {
    const text = JSON.stringify(offer);
    // Most windows have no extension with something to add.
    const nothing = !offer.sources && !offer.credentials && !offer.pushErrors && !offer.details
      && !offer.publishers.length && offer.repositories.every(({ protection, after }) => !protection.length && !after.length);
    if (text === offered || nothing && !offered) return;
    offered = nothing ? undefined : text;
    send(offer);
  };
}
