import { vi, describe, expect, it } from 'vitest';
import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { HistoryPage } from '../pages/HistoryPage';
import { makeMonitor, renderWithI18n } from './helpers';
import type { HistoryPoint } from '../types';

vi.mock('recharts', () => ({
  ResponsiveContainer: ({children}: {children: ReactNode}) => <div>{children}</div>,
  LineChart: ({data}: {data: unknown}) => <pre data-testid="chart-data">{JSON.stringify(data)}</pre>,
  Line: () => null, Tooltip: () => null, XAxis: () => null, YAxis: () => null, CartesianGrid: () => null,
}));
const capturedAt = new Date().toISOString();
const clear = vi.fn(async () => undefined);

describe('History page interactions', () => {
  it('defaults to Weekly, preserves a manual selection, and excludes archived monitors', async () => {
    const m = makeMonitor({id:'active',accountName:'Active fixture',usageWindows:[{id:'short',label:'5-hour limit'},{id:'weekly',label:'Weekly limit'}]});
    const history: HistoryPoint[] = [{id:'p',monitorId:m.id,capturedAt,status:'healthy',usageWindows:[{id:'short',label:'5-hour limit',usedPercent:80},{id:'weekly',label:'Weekly limit',usedPercent:12}]}];
    renderWithI18n(<HistoryPage monitors={[m,makeMonitor({archived:true,accountName:'Archived fixture'})]} history={history} onClearHistory={clear}/>);
    expect(screen.queryByText(/Archived fixture/)).not.toBeInTheDocument();
    const picker = screen.getByRole('combobox', {name:'Usage window'});
    expect(within(picker).getByRole('option',{name:'Weekly limit'})).toHaveProperty('selected',true);
    expect(screen.getByTestId('chart-data')).toHaveTextContent('"plotValue":12');
    await userEvent.selectOptions(picker, screen.getByRole('option',{name:'5-hour limit'}));
    expect(screen.getByTestId('chart-data')).toHaveTextContent('"plotValue":80');
    expect(within(picker).getByRole('option',{name:'5-hour limit'})).toHaveProperty('selected',true);
  });
  it('plots budget instead of balance and separates historical currencies', async () => {
    const m = makeMonitor({id:'api',monitorType:'api',billingMode:'postpaid',currency:'USD',budget:100});
    const history: HistoryPoint[] = [
      {id:'usd', monitorId:m.id,capturedAt,status:'healthy',budget:100,balance:12,currency:'USD'},
      {id:'cny', monitorId:m.id,capturedAt,status:'healthy',budget:500,balance:42,currency:'CNY'},
    ];
    renderWithI18n(<HistoryPage monitors={[m]} history={history} onClearHistory={clear}/>);
    await userEvent.selectOptions(screen.getByRole('combobox',{name:'Metric'}),'budget');
    expect(screen.getByTestId('chart-data')).toHaveTextContent('"plotValue":100');
    expect(screen.getByTestId('chart-data')).not.toHaveTextContent('"id":"cny"');
    await userEvent.selectOptions(screen.getByRole('combobox',{name:'Currency'}),'CNY');
    expect(screen.getByTestId('chart-data')).toHaveTextContent('"plotValue":500');
    expect(screen.getByTestId('chart-data')).not.toHaveTextContent('"id":"usd"');
  });
  it('retains interior missing samples as gaps instead of connecting over them', () => {
    const m = makeMonitor({id:'gaps',usageWindows:[{id:'w',label:'Weekly limit'}]});
    const history: HistoryPoint[] = [10,undefined,30].map((v,i)=>({id:`p${i}`,monitorId:m.id,capturedAt:new Date(Date.now()-(3-i)*60000).toISOString(),status:'healthy',usageWindows:[{id:'w',label:'Weekly limit',usedPercent:v}]}));
    renderWithI18n(<HistoryPage monitors={[m]} history={history} onClearHistory={clear}/>);
    const data = JSON.parse(screen.getByTestId('chart-data').textContent!) as Array<{id:string;plotValue?:number;timestamp:number}>;
    expect(data.map(p=>p.plotValue)).toEqual([10,undefined,30]);
    expect(data[1].timestamp-data[0].timestamp).toBe(60000);
  });
});
