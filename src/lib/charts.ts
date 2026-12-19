import { use } from "echarts/core";
import { BarChart, LineChart, PieChart } from "echarts/charts";
import {
  GraphicComponent,
  GridComponent,
  LegendComponent,
  MarkLineComponent,
  TooltipComponent,
} from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";

use([
  CanvasRenderer, BarChart, LineChart, PieChart,
  GraphicComponent, GridComponent, LegendComponent, MarkLineComponent, TooltipComponent,
]);

export { graphic, init } from "echarts/core";
