// Nobody looks for the programs of the test server.
export const ProcessDataFlag = { None: 0, Memory: 1, CommandLine: 2 };
export const getProcessTree = (pid, tell) => tell({ pid, name: '', children: [] });
export const getProcessList = (pid, tell) => tell([]);
export const getProcessCpuUsage = (list, tell) => tell(list);
