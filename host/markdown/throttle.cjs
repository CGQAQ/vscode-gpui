// Runs at once and then at most once in each period, with the last arguments.
module.exports = (run, wait) => {
  let timer, latest;
  const next = () => {
    timer = undefined;
    if (!latest) return;
    const args = latest;
    latest = undefined;
    timer = setTimeout(next, wait);
    run(...args);
  };
  return (...args) => {
    if (timer) return void (latest = args);
    timer = setTimeout(next, wait);
    run(...args);
  };
};
