import { Component, lazy, Suspense, useState, type ReactNode } from 'react'
import { RotateCw } from 'lucide-react'
import { Button, Empty, Spinner } from '../shared'

const loadSearch = () => import('../search').then(({ SearchCenter }) => ({ default: SearchCenter }))

export function SearchPage() {
  // React caches a rejected import on its lazy component. Keep that component
  // stable while mounted, but give a user-initiated retry a fresh loader.
  const [Search] = useState(() => lazy(loadSearch))
  return (
    <Suspense fallback={<Spinner text="正在读取采集资料" />}>
      <Search />
    </Suspense>
  )
}

// Mounted inside the persistent feed and tracking sessions. Retrying a view
// must not restart those sessions or replay the user's last command.
export class PageBoundary extends Component<
  { title: string; children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false }

  static getDerivedStateFromError() {
    return { failed: true }
  }

  render() {
    if (!this.state.failed) return this.props.children
    return (
      <section className="card" role="alert">
        <Empty
          title={this.props.title + '加载中断'}
          desc="可以重试当前页面，或通过导航打开其他页面。"
        >
          <Button icon={RotateCw} onClick={() => this.setState({ failed: false })}>
            重试本页
          </Button>
        </Empty>
      </section>
    )
  }
}
